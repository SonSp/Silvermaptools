use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use image::imageops::FilterType;
use image::GrayImage;
use serde::Serialize;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::cv_engine::{CvEngine, PoseResult, BASE_MINIMAP_SIZE};

#[derive(Clone, Debug, Serialize)]
pub struct TrackerSnapshot {
    pub status: String, // "waiting" | "tracking" | "paused"
    pub px_x: f32,
    pub px_y: f32,
    pub lat: f32,
    pub lng: f32,
    pub heading_deg: f32,
    pub score: f32,
    pub latency_ms: f32,
    pub window_found: bool,
    pub expanded: bool,
    pub click_through: bool,
    pub opacity: f32,
    pub datapack_dir: String,
}

impl Default for TrackerSnapshot {
    fn default() -> Self {
        Self {
            status: "waiting".to_string(),
            px_x: 3072.0,
            px_y: 2048.0,
            lat: 2048.0,
            lng: 3072.0,
            heading_deg: 0.0,
            score: 0.0,
            latency_ms: 0.0,
            window_found: false,
            expanded: false,
            click_through: false,
            opacity: 0.92,
            datapack_dir: String::new(),
        }
    }
}

pub struct SharedTracker {
    pub state: RwLock<TrackerSnapshot>,
    pub engine: RwLock<Option<Arc<CvEngine>>>,
    pub force_relocate: AtomicBool,
    pub roi_params: RwLock<(f32, f32, f32)>,
    pub target_keyword: RwLock<String>,
}

impl SharedTracker {
    pub fn new(datapack_dir: String, keyword: String, roi: (f32, f32, f32), expanded: bool, opacity: f32) -> Self {
        let mut init = TrackerSnapshot::default();
        init.datapack_dir = datapack_dir;
        init.expanded = expanded;
        init.opacity = opacity;
        Self {
            state: RwLock::new(init),
            engine: RwLock::new(None),
            force_relocate: AtomicBool::new(false),
            roi_params: RwLock::new(roi),
            target_keyword: RwLock::new(keyword),
        }
    }

    pub fn set_engine(&self, engine: Arc<CvEngine>, datapack_dir: String) {
        if let Ok(mut g) = self.engine.write() {
            *g = Some(engine);
        }
        if let Ok(mut s) = self.state.write() {
            s.datapack_dir = datapack_dir;
            s.status = "waiting".to_string();
        }
        self.force_relocate.store(true, Ordering::Relaxed);
    }
}

struct CaptureFlags {
    shared: Arc<SharedTracker>,
}

struct WgcHandler {
    shared: Arc<SharedTracker>,
    last_tick: Instant,
    last_pose: Option<PoseResult>,
    fail_streak: u32,
}

impl GraphicsCaptureApiHandler for WgcHandler {
    type Flags = CaptureFlags;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            shared: ctx.flags.shared,
            last_tick: Instant::now() - Duration::from_millis(200),
            last_pose: None,
            fail_streak: 0,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        if self.last_tick.elapsed() < Duration::from_millis(50) {
            return Ok(());
        }
        let t0 = Instant::now();
        self.last_tick = t0;

        let engine_opt = self.shared.engine.read().ok().and_then(|g| g.clone());
        let Some(engine) = engine_opt else {
            return Ok(());
        };

        let w = frame.width();
        let h = frame.height();
        if w < 320 || h < 240 {
            return Ok(());
        }

        let (cx_r, cy_r, r_r) = *self.shared.roi_params.read().unwrap();
        let scale = (w as f32 / 1920.0).min(h as f32 / 1080.0);
        let cx = cx_r * 1920.0 * scale;
        let cy = cy_r * 1080.0 * scale;
        let r = r_r * 1080.0 * scale;

        let x1 = (cx - r).round().max(0.0) as u32;
        let y1 = (cy - r).round().max(0.0) as u32;
        let x2 = ((cx + r).round() as u32).min(w);
        let y2 = ((cy + r).round() as u32).min(h);
        if x2 <= x1 + 16 || y2 <= y1 + 16 {
            return Ok(());
        }

        let crop_buf = frame.buffer_crop(x1, y1, x2, y2)?;
        let cw = x2 - x1;
        let ch = y2 - y1;
        let mut nopad = Vec::new();
        let bytes = crop_buf.as_nopadding_buffer(&mut nopad);
        if bytes.len() < (cw * ch * 4) as usize {
            return Ok(());
        }

        let mut gray = GrayImage::new(cw, ch);
        let mut sum_luma = 0.0f64;
        for dy in 0..ch {
            let row_off = (dy * cw) as usize * 4;
            for dx in 0..cw {
                let idx = row_off + (dx as usize) * 4;
                let b = bytes[idx] as f32;
                let g = bytes[idx + 1] as f32;
                let r_ch = bytes[idx + 2] as f32;
                let luma = 0.114 * b + 0.587 * g + 0.299 * r_ch;
                sum_luma += luma as f64;
                gray.put_pixel(dx, dy, image::Luma([luma.round() as u8]));
            }
        }
        let mean_luma = sum_luma / (cw * ch) as f64;
        if mean_luma <= 1.0 {
            return Ok(());
        }

        let resized = if cw == BASE_MINIMAP_SIZE && ch == BASE_MINIMAP_SIZE {
            gray
        } else {
            image::imageops::resize(&gray, BASE_MINIMAP_SIZE, BASE_MINIMAP_SIZE, FilterType::Triangle)
        };
        let minimap_164: Vec<f32> = resized.as_raw().iter().map(|&v| v as f32).collect();

        let force = self.shared.force_relocate.swap(false, Ordering::Relaxed);
        if force {
            self.last_pose = None;
            self.fail_streak = 0;
        }

        let pose_opt = if let Some(ref prev) = self.last_pose {
            if let Some(loc) = engine.track_local(&minimap_164, prev) {
                self.fail_streak = 0;
                Some(loc)
            } else {
                self.fail_streak += 1;
                if self.fail_streak % 10 == 0 {
                    engine.locate_global(&minimap_164)
                } else {
                    None
                }
            }
        } else {
            engine.locate_global(&minimap_164)
        };

        let dt_ms = t0.elapsed().as_secs_f32() * 1000.0;
        if let Ok(mut st) = self.shared.state.write() {
            st.window_found = true;
            st.latency_ms = dt_ms;
            if let Some(pose) = pose_opt {
                st.status = "tracking".to_string();
                st.px_x = pose.px_x;
                st.px_y = pose.px_y;
                st.lng = pose.px_x;
                st.lat = 4096.0 - pose.px_y;
                st.heading_deg = -pose.angle_deg;
                st.score = pose.score;
                self.last_pose = Some(pose);
            } else if self.last_pose.is_some() && self.fail_streak >= 3 {
                st.status = "paused".to_string();
                st.score = 0.0;
            } else if self.last_pose.is_none() {
                st.status = "waiting".to_string();
            }
        }

        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        if let Ok(mut st) = self.shared.state.write() {
            st.window_found = false;
            st.status = "waiting".to_string();
        }
        Ok(())
    }
}

pub fn spawn_capture_loop(shared: Arc<SharedTracker>) {
    thread::spawn(move || loop {
        let keyword = shared.target_keyword.read().unwrap().clone();
        if let Ok(window) = Window::from_contains_name(&keyword) {
            if let Ok(mut st) = shared.state.write() {
                st.window_found = true;
            }
            let settings = Settings::new(
                window,
                CursorCaptureSettings::WithoutCursor,
                DrawBorderSettings::Default,
                SecondaryWindowSettings::Default,
                MinimumUpdateIntervalSettings::Default,
                DirtyRegionSettings::Default,
                ColorFormat::Bgra8,
                CaptureFlags {
                    shared: Arc::clone(&shared),
                },
            );
            let _ = WgcHandler::start(settings);
        } else if let Ok(mut st) = shared.state.write() {
            st.window_found = false;
            st.status = "waiting".to_string();
        }
        thread::sleep(Duration::from_millis(1200));
    });
}
