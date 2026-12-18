use std::path::Path;

use image::imageops::FilterType;
use image::GrayImage;
use rayon::prelude::*;

pub const BASE_MINIMAP_SIZE: u32 = 164; // 2 * 82
pub const BASE_MINIMAP_SCALE: f32 = 1.37;
pub const MASK_INNER_R: f32 = 18.0;
pub const MASK_OUTER_R: f32 = 74.0;

const COARSE_SCALE: f32 = 0.125; // 768x512
const MEDIUM_SCALE: f32 = 0.25;  // 1536x1024
const FINE_SCALE: f32 = 0.5;     // 3072x2048

const SCORE_TRACK_MIN: f32 = 0.52;
const MAX_STEP_PX: f32 = 65.0;
const EMA_ALPHA_POS: f32 = 0.78;
const EMA_ALPHA_ANG: f32 = 0.72;

#[derive(Clone, Debug)]
pub struct PoseResult {
    pub px_x: f32,
    pub px_y: f32,
    pub angle_deg: f32,
    pub score: f32,
}

#[derive(Clone)]
struct GrayLevel {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl GrayLevel {
    fn from_gray(img: &GrayImage, scale: f32) -> Self {
        let w = (img.width() as f32 * scale).round() as u32;
        let h = (img.height() as f32 * scale).round() as u32;
        let resized = if (scale - 1.0).abs() < 1e-4 {
            img.clone()
        } else {
            image::imageops::resize(img, w, h, FilterType::Triangle)
        };
        let data = resized.as_raw().iter().map(|&v| v as f32).collect();
        Self {
            w: w as usize,
            h: h as usize,
            data,
        }
    }
}

struct RingTemplate {
    size: usize,
    /// (offset_in_patch_y, offset_in_patch_x, zero_mean_val)
    samples: Vec<(usize, usize, f32)>,
    inv_norm: f32,
}

fn build_ring_template(
    minimap_164: &[f32],
    angle_deg: f32,
    level_scale: f32,
    sample_stride: usize,
) -> RingTemplate {
    let tpl_scale = BASE_MINIMAP_SCALE * level_scale;
    let out_size = ((BASE_MINIMAP_SIZE as f32) * tpl_scale).round().max(16.0) as usize;
    let half_out = (out_size as f32) * 0.5;
    let half_src = (BASE_MINIMAP_SIZE as f32) * 0.5;

    // Warp by -angle_deg (inverse mapping from de-rotated template back to source minimap)
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let inv_scale = 1.0 / tpl_scale;

    let r_in = MASK_INNER_R * tpl_scale;
    let r_out = MASK_OUTER_R * tpl_scale;
    let r_in_sq = r_in * r_in;
    let r_out_sq = r_out * r_out;

    let mut raw_samples = Vec::with_capacity(out_size * out_size / (sample_stride * sample_stride));
    let src_sz = BASE_MINIMAP_SIZE as usize;

    for y in (0..out_size).step_by(sample_stride) {
        let dy = (y as f32) + 0.5 - half_out;
        for x in (0..out_size).step_by(sample_stride) {
            let dx = (x as f32) + 0.5 - half_out;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < r_in_sq || dist_sq > r_out_sq {
                continue;
            }
            // Inverse rotation matching cv2.getRotationMatrix2D(center, angle_deg, tpl_scale)
            let sx = (dx * cos_a - dy * sin_a) * inv_scale + half_src;
            let sy = (dx * sin_a + dy * cos_a) * inv_scale + half_src;
            let x0 = sx.floor() as isize;
            let y0 = sy.floor() as isize;
            if x0 < 0 || y0 < 0 || x0 + 1 >= src_sz as isize || y0 + 1 >= src_sz as isize {
                continue;
            }
            let fx = sx - (x0 as f32);
            let fy = sy - (y0 as f32);
            let idx00 = (y0 as usize) * src_sz + (x0 as usize);
            let v00 = minimap_164[idx00];
            let v10 = minimap_164[idx00 + 1];
            let v01 = minimap_164[idx00 + src_sz];
            let v11 = minimap_164[idx00 + src_sz + 1];
            let val = (v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy)
                + (v01 * (1.0 - fx) + v11 * fx) * fy;
            raw_samples.push((y, x, val));
        }
    }

    let n = raw_samples.len().max(1) as f32;
    let mean = raw_samples.iter().map(|s| s.2).sum::<f32>() / n;
    let mut sum_sq = 0.0f32;
    let samples: Vec<(usize, usize, f32)> = raw_samples
        .into_iter()
        .map(|(y, x, v)| {
            let d = v - mean;
            sum_sq += d * d;
            (y, x, d)
        })
        .collect();

    let inv_norm = if sum_sq > 1e-3 {
        1.0 / sum_sq.sqrt()
    } else {
        0.0
    };

    RingTemplate {
        size: out_size,
        samples,
        inv_norm,
    }
}

#[inline]
fn zncc_at(level: &GrayLevel, tpl: &RingTemplate, top_y: usize, left_x: usize) -> f32 {
    if tpl.inv_norm == 0.0 || tpl.samples.is_empty() {
        return -1.0;
    }
    let w = level.w;
    let data = &level.data;
    let mut sum_i = 0.0f32;
    let mut sum_ii = 0.0f32;
    let mut sum_it = 0.0f32;
    let n = tpl.samples.len() as f32;

    for &(sy, sx, t_val) in &tpl.samples {
        let v = unsafe { *data.get_unchecked((top_y + sy) * w + (left_x + sx)) };
        sum_i += v;
        sum_ii += v * v;
        sum_it += v * t_val;
    }

    let var_i = (sum_ii - (sum_i * sum_i) / n).max(0.0);
    if var_i < 1e-3 {
        return -1.0;
    }
    (sum_it * tpl.inv_norm) / var_i.sqrt()
}

fn search_window(
    level: &GrayLevel,
    tpl: &RingTemplate,
    x_min: usize,
    y_min: usize,
    x_max: usize,
    y_max: usize,
    step: usize,
) -> (f32, usize, usize) {
    let mut best_score = -1.0f32;
    let mut best_x = x_min;
    let mut best_y = y_min;
    let max_top = level.h.saturating_sub(tpl.size);
    let max_left = level.w.saturating_sub(tpl.size);
    let y1 = y_max.min(max_top);
    let x1 = x_max.min(max_left);

    for ty in (y_min..=y1).step_by(step) {
        for tx in (x_min..=x1).step_by(step) {
            let s = zncc_at(level, tpl, ty, tx);
            if s > best_score {
                best_score = s;
                best_x = tx;
                best_y = ty;
            }
        }
    }
    (best_score, best_x, best_y)
}

pub fn wrap_angle_deg(a: f32) -> f32 {
    let mut r = (a + 180.0) % 360.0;
    if r < 0.0 {
        r += 360.0;
    }
    r - 180.0
}

fn lerp_angle_deg(prev_a: f32, new_a: f32, alpha: f32) -> f32 {
    let diff = wrap_angle_deg(new_a - prev_a);
    wrap_angle_deg(prev_a + alpha * diff)
}

pub struct CvEngine {
    coarse: GrayLevel,
    medium: GrayLevel,
    fine: GrayLevel,
}

impl CvEngine {
    pub fn from_map_file(path: &Path) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("Failed to open map {:?}: {}", path, e))?
            .to_luma8();
        Ok(Self {
            coarse: GrayLevel::from_gray(&img, COARSE_SCALE),
            medium: GrayLevel::from_gray(&img, MEDIUM_SCALE),
            fine: GrayLevel::from_gray(&img, FINE_SCALE),
        })
    }

    pub fn locate_global(&self, minimap_164: &[f32]) -> Option<PoseResult> {
        // Stage 1: Coarse search across 24 angles (15 deg step) in parallel
        let angles: Vec<f32> = (-180..180).step_by(15).map(|a| a as f32).collect();
        let max_top = self.coarse.h.saturating_sub(32);
        let max_left = self.coarse.w.saturating_sub(32);

        let mut candidates: Vec<(f32, f32, f32, f32)> = angles
            .par_iter()
            .map(|&ang| {
                let tpl = build_ring_template(minimap_164, ang, COARSE_SCALE, 1);
                let mut top_candidates = Vec::new();
                let mut best_s = -1.0f32;
                let mut best_x = 0usize;
                let mut best_y = 0usize;
                let y_lim = self.coarse.h.saturating_sub(tpl.size).min(max_top);
                let x_lim = self.coarse.w.saturating_sub(tpl.size).min(max_left);

                for ty in (0..=y_lim).step_by(2) {
                    for tx in (0..=x_lim).step_by(2) {
                        let s = zncc_at(&self.coarse, &tpl, ty, tx);
                        if s > best_s {
                            best_s = s;
                            best_x = tx;
                            best_y = ty;
                        }
                    }
                }
                let cx = ((best_x as f32) + (tpl.size as f32) * 0.5) / COARSE_SCALE;
                let cy = ((best_y as f32) + (tpl.size as f32) * 0.5) / COARSE_SCALE;
                top_candidates.push((best_s, cx, cy, ang));
                top_candidates
            })
            .flatten()
            .collect();

        candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        candidates.truncate(8);

        // Stage 2: Medium refinement around Top-8 candidates
        let mut med_best: Vec<(f32, f32, f32, f32)> = candidates
            .par_iter()
            .map(|&(_, cx, cy, ang)| {
                let mut local_best = (-1.0f32, cx, cy, ang);
                for da in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
                    let a = wrap_angle_deg(ang + da);
                    let tpl = build_ring_template(minimap_164, a, MEDIUM_SCALE, 2);
                    let half = (tpl.size as f32) * 0.5;
                    let rad = 24.0;
                    let x0 = ((cx * MEDIUM_SCALE - half - rad).max(0.0)) as usize;
                    let y0 = ((cy * MEDIUM_SCALE - half - rad).max(0.0)) as usize;
                    let x1 = ((cx * MEDIUM_SCALE - half + rad).max(0.0)) as usize;
                    let y1 = ((cy * MEDIUM_SCALE - half + rad).max(0.0)) as usize;
                    let (s, bx, by) = search_window(&self.medium, &tpl, x0, y0, x1, y1, 2);
                    if s > local_best.0 {
                        local_best = (
                            s,
                            ((bx as f32) + half) / MEDIUM_SCALE,
                            ((by as f32) + half) / MEDIUM_SCALE,
                            a,
                        );
                    }
                }
                local_best
            })
            .collect();

        med_best.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let top_m = med_best.first().copied()?;

        // Stage 3: Fine refinement at 0.5x map resolution
        let mut best_pose = PoseResult {
            px_x: top_m.1,
            px_y: top_m.2,
            angle_deg: top_m.3,
            score: -1.0,
        };
        for da in [-4.0f32, -2.0, 0.0, 2.0, 4.0] {
            let a = wrap_angle_deg(top_m.3 + da);
            let tpl = build_ring_template(minimap_164, a, FINE_SCALE, 2);
            let half = (tpl.size as f32) * 0.5;
            let rad = 16.0;
            let x0 = ((top_m.1 * FINE_SCALE - half - rad).max(0.0)) as usize;
            let y0 = ((top_m.2 * FINE_SCALE - half - rad).max(0.0)) as usize;
            let x1 = ((top_m.1 * FINE_SCALE - half + rad).max(0.0)) as usize;
            let y1 = ((top_m.2 * FINE_SCALE - half + rad).max(0.0)) as usize;
            let (s, bx, by) = search_window(&self.fine, &tpl, x0, y0, x1, y1, 1);
            if s > best_pose.score {
                best_pose = PoseResult {
                    px_x: ((bx as f32) + half) / FINE_SCALE,
                    px_y: ((by as f32) + half) / FINE_SCALE,
                    angle_deg: a,
                    score: s,
                };
            }
        }

        if best_pose.score >= 0.45 {
            Some(best_pose)
        } else {
            None
        }
    }

    pub fn track_local(&self, minimap_164: &[f32], prev: &PoseResult) -> Option<PoseResult> {
        // Coarse angle search [-12, 0, +12] in parallel
        let coarse_best = [-12.0f32, 0.0, 12.0]
            .par_iter()
            .map(|&da| {
                let a = wrap_angle_deg(prev.angle_deg + da);
                let tpl = build_ring_template(minimap_164, a, FINE_SCALE, 3);
                let half = (tpl.size as f32) * 0.5;
                let rad = 36.0; // ~72 full-res px radius (plenty for 20 Hz)
                let x0 = ((prev.px_x * FINE_SCALE - half - rad).max(0.0)) as usize;
                let y0 = ((prev.px_y * FINE_SCALE - half - rad).max(0.0)) as usize;
                let x1 = ((prev.px_x * FINE_SCALE - half + rad).max(0.0)) as usize;
                let y1 = ((prev.px_y * FINE_SCALE - half + rad).max(0.0)) as usize;
                let (s, bx, by) = search_window(&self.fine, &tpl, x0, y0, x1, y1, 2);
                PoseResult {
                    px_x: ((bx as f32) + half) / FINE_SCALE,
                    px_y: ((by as f32) + half) / FINE_SCALE,
                    angle_deg: a,
                    score: s,
                }
            })
            .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal))?;

        if coarse_best.score < SCORE_TRACK_MIN * 0.85 {
            return None;
        }

        // Fine 1px + ±4 deg refinement in parallel
        let best = [-4.0f32, 0.0, 4.0]
            .par_iter()
            .map(|&da| {
                let a = wrap_angle_deg(coarse_best.angle_deg + da);
                let tpl = build_ring_template(minimap_164, a, FINE_SCALE, 3);
                let half = (tpl.size as f32) * 0.5;
                let rad = 6.0;
                let x0 = ((coarse_best.px_x * FINE_SCALE - half - rad).max(0.0)) as usize;
                let y0 = ((coarse_best.px_y * FINE_SCALE - half - rad).max(0.0)) as usize;
                let x1 = ((coarse_best.px_x * FINE_SCALE - half + rad).max(0.0)) as usize;
                let y1 = ((coarse_best.px_y * FINE_SCALE - half + rad).max(0.0)) as usize;
                let (s, bx, by) = search_window(&self.fine, &tpl, x0, y0, x1, y1, 1);
                PoseResult {
                    px_x: ((bx as f32) + half) / FINE_SCALE,
                    px_y: ((by as f32) + half) / FINE_SCALE,
                    angle_deg: a,
                    score: s,
                }
            })
            .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal))?;

        let step = ((best.px_x - prev.px_x).powi(2) + (best.px_y - prev.px_y).powi(2)).sqrt();
        if best.score >= SCORE_TRACK_MIN && step <= MAX_STEP_PX {
            Some(PoseResult {
                px_x: EMA_ALPHA_POS * best.px_x + (1.0 - EMA_ALPHA_POS) * prev.px_x,
                px_y: EMA_ALPHA_POS * best.px_y + (1.0 - EMA_ALPHA_POS) * prev.px_y,
                angle_deg: lerp_angle_deg(prev.angle_deg, best.angle_deg, EMA_ALPHA_ANG),
                score: best.score,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Instant;

    #[test]
    #[ignore = "Requires local SMT_MAP_PATH and SMT_SAMPLES_DIR environment variables"]
    fn test_8_real_screenshots() {
        let map_path = PathBuf::from(
            std::env::var("SMT_MAP_PATH").expect("Set SMT_MAP_PATH to local map.webp"),
        );
        let samples_dir = PathBuf::from(
            std::env::var("SMT_SAMPLES_DIR").expect("Set SMT_SAMPLES_DIR to local 1080p PNG folder"),
        );
        let t_load = Instant::now();
        let engine = CvEngine::from_map_file(&map_path).expect("load map.webp");
        println!("Map pyramid built in {:.1} ms", t_load.elapsed().as_secs_f64() * 1000.0);

        let mut pngs: Vec<PathBuf> = fs::read_dir(&samples_dir)
            .expect("read samples dir")
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
            .collect();
        pngs.sort();
        assert_eq!(pngs.len(), 8, "Expected 8 screenshots");

        let mut ok = 0;
        for p in &pngs {
            let img = image::open(p).expect("open screenshot").to_rgba8();
            let crop = image::imageops::crop_imm(
                &img,
                189 - 82,
                142 - 82,
                BASE_MINIMAP_SIZE,
                BASE_MINIMAP_SIZE,
            )
            .to_image();
            let minimap_164: Vec<f32> = crop
                .pixels()
                .map(|px| 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32)
                .collect();

            let t0 = Instant::now();
            let res = engine.locate_global(&minimap_164);
            let dt_g = t0.elapsed().as_secs_f64() * 1000.0;

            if let Some(pose) = res {
                ok += 1;
                let t1 = Instant::now();
                let loc = engine.track_local(&minimap_164, &pose);
                let dt_l = t1.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "{:<32} | OK | score={:.3} | ang={:>6.1} | pos=({:>6.1},{:>6.1}) | global={:>5.1}ms | local={:>4.2}ms | local_ok={}",
                    p.file_name().unwrap().to_string_lossy(),
                    pose.score,
                    pose.angle_deg,
                    pose.px_x,
                    pose.px_y,
                    dt_g,
                    dt_l,
                    loc.is_some()
                );
            } else {
                println!(
                    "{:<32} | FAIL | global={:>5.1}ms",
                    p.file_name().unwrap().to_string_lossy(),
                    dt_g
                );
            }
        }
        assert_eq!(ok, 8, "Expected 8/8 screenshots to match!");
    }
}
