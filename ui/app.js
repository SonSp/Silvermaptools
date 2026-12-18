(function () {
  const MAP_W = 6144;
  const MAP_H = 4096;

  const canvas = document.getElementById('mapCanvas');
  const ctx = canvas.getContext('2d', { alpha: false });
  const shell = document.getElementById('shell');

  const cam = {
    x: 3072,
    y: 2048,
    zoom: 1.0,
    rotRad: 0.0,
    targetX: 3072,
    targetY: 2048,
    targetRot: 0.0,
  };

  const player = {
    x: 3072,
    y: 2048,
    headingDeg: 0,
    targetX: 3072,
    targetY: 2048,
    targetHeading: 0,
    active: false,
  };

  let autoFollow = true;
  let rotateMap = false;
  let hideCollected = false;
  let showProvisional = false;
  let showGuide = true;
  let isDragging = false;
  let dragStart = { x: 0, y: 0, camX: 0, camY: 0 };
  let movedDuringDrag = false;

  const collectedSet = new Set();
  const enabledItems = new Set();
  const itemMeta = new Map();
  const iconImages = new Map();
  const itemCounts = new Map();
  const markers = [];

  const mapImg = new Image();
  let mapReady = false;
  mapImg.onload = function () { mapReady = true; };
  mapImg.src = '/pack/assets/map.webp';

  function normAssetUrl(rel) {
    if (!rel) return '';
    return '/pack/' + String(rel).replace(/^\.\//, '');
  }

  function updateFilterCount() {
    const el = document.getElementById('filterCount');
    if (el) el.textContent = enabledItems.size + '/' + itemMeta.size;
  }

  function renderFilterDrawer() {
    const body = document.getElementById('filterBody');
    if (!body || typeof categories === 'undefined') return;
    body.innerHTML = '';

    categories.forEach(function (cat) {
      const grp = document.createElement('div');
      const head = document.createElement('div');
      head.className = 'fd-group-head';
      head.innerHTML = '<span>' + cat.name + '</span>';

      const ops = document.createElement('div');
      ops.className = 'fd-group-ops';

      const btnAll = document.createElement('button');
      btnAll.className = 'fd-op-btn';
      btnAll.textContent = '全选';
      btnAll.addEventListener('click', function () {
        (cat.items || []).forEach(function (it) { enabledItems.add(it.id); });
        renderFilterDrawer();
        updateFilterCount();
      });

      const btnNone = document.createElement('button');
      btnNone.className = 'fd-op-btn';
      btnNone.textContent = '清空';
      btnNone.addEventListener('click', function () {
        (cat.items || []).forEach(function (it) { enabledItems.delete(it.id); });
        renderFilterDrawer();
        updateFilterCount();
      });

      ops.appendChild(btnAll);
      ops.appendChild(btnNone);
      head.appendChild(ops);
      grp.appendChild(head);

      const itemsWrap = document.createElement('div');
      itemsWrap.className = 'fd-items';
      (cat.items || []).forEach(function (it) {
        const chip = document.createElement('button');
        chip.className = 'fd-item' + (enabledItems.has(it.id) ? ' active' : '');
        const cnt = itemCounts.get(it.id) || 0;
        const icUrl = normAssetUrl(it.icon);
        chip.innerHTML =
          (icUrl ? '<img src="' + icUrl + '" alt="">' : '') +
          '<span>' + it.name + '</span>' +
          '<span class="cnt">' + cnt + '</span>';
        chip.addEventListener('click', function () {
          if (enabledItems.has(it.id)) {
            enabledItems.delete(it.id);
          } else {
            enabledItems.add(it.id);
          }
          chip.classList.toggle('active', enabledItems.has(it.id));
          updateFilterCount();
        });
        itemsWrap.appendChild(chip);
      });

      grp.appendChild(itemsWrap);
      body.appendChild(grp);
    });
  }

  function initPackData() {
    if (typeof categories !== 'undefined' && Array.isArray(categories)) {
      categories.forEach(function (cat) {
        (cat.items || []).forEach(function (it) {
          itemMeta.set(it.id, { color: it.color || '#FFC107', icon: it.icon, name: it.name });
          if (it.visible !== false) {
            enabledItems.add(it.id);
          }
          if (it.icon && !iconImages.has(it.icon)) {
            const img = new Image();
            img.src = normAssetUrl(it.icon);
            iconImages.set(it.icon, img);
          }
        });
      });
    }

    if (typeof markersData !== 'undefined' && Array.isArray(markersData)) {
      markersData.forEach(function (m) {
        // Skip indoor/sewer markers on main surface map to avoid duplicate pins
        if (m.indoor) return;
        if (!Array.isArray(m.pos) || m.pos.length < 2) return;
        const mx = Number(m.pos[1]);
        const my = MAP_H - Number(m.pos[0]);
        if (!Number.isFinite(mx) || !Number.isFinite(my)) return;
        const isProv = Boolean(m.provisional);
        const displayName = m.title ? (m.name + ' · ' + m.title) : (m.name || m.id);
        let noteText = m.note || m.rewardNote || '';
        if (!noteText && Array.isArray(m.rewards) && m.rewards.length > 0) {
          noteText = '奖励: ' + m.rewards.map(function (rw) {
            return rw.name + (rw.count > 1 ? '×' + rw.count : '');
          }).join('、');
        }
        let rangeBox = null;
        if (Array.isArray(m.range) && m.range.length === 2) {
          const p1 = m.range[0], p2 = m.range[1];
          if (Array.isArray(p1) && Array.isArray(p2)) {
            rangeBox = {
              x1: Math.min(p1[1], p2[1]),
              y1: MAP_H - Math.max(p1[0], p2[0]),
              x2: Math.max(p1[1], p2[1]),
              y2: MAP_H - Math.min(p1[0], p2[0]),
            };
          }
        }
        markers.push({
          id: m.id,
          catId: m.categoryId,
          itemId: m.itemId,
          name: displayName,
          shortTitle: m.title || displayName,
          mx: mx,
          my: my,
          image: normAssetUrl(m.image),
          note: noteText,
          rangeBox: rangeBox,
          provisional: isProv,
        });
        if (!isProv) {
          itemCounts.set(m.itemId, (itemCounts.get(m.itemId) || 0) + 1);
        }
      });
    }

    updateFilterCount();
    renderFilterDrawer();
  }

  function syncProgressFromServer() {
    fetch('/__smt/progress')
      .then(function (r) { return r.json(); })
      .then(function (ids) {
        if (Array.isArray(ids)) {
          collectedSet.clear();
          ids.forEach(function (id) { collectedSet.add(id); });
        }
      })
      .catch(function () {});
  }

  function saveProgress() {
    fetch('/__smt/progress', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(Array.from(collectedSet)),
    }).catch(function () {});
  }

  function sendCmd(action) {
    return fetch('/__smt/cmd', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ action: action }),
    }).catch(function () {});
  }

  // Side preview window communication
  let pinnedMarkerId = null;
  let lastPreviewKey = 'hide';

  function findColocatedMarkers(target) {
    const out = [];
    for (let i = 0; i < markers.length; i++) {
      const m = markers[i];
      if (!isMarkerVisible(m)) continue;
      if (Math.abs(m.mx - target.mx) < 1.5 && Math.abs(m.my - target.my) < 1.5) {
        out.push(m);
      }
    }
    return out;
  }

  function pushPreview(mode, marker) {
    const colocated = marker ? findColocatedMarkers(marker) : [];
    const subItems = colocated.map(function (cm) {
      return { id: cm.id, title: cm.shortTitle, collected: collectedSet.has(cm.id) };
    });
    const key = mode === 'hide'
      ? 'hide'
      : mode + ':' + marker.id + ':' + subItems.map(function (s) { return s.collected ? 1 : 0; }).join(',');
    if (key === lastPreviewKey) return;
    lastPreviewKey = key;

    const payload = mode === 'hide'
      ? { mode: 'hide' }
      : {
          mode: mode,
          id: marker.id,
          name: subItems.length > 1 ? (marker.name.split(' · ')[0] + ' (' + subItems.length + '条)') : marker.name,
          note: marker.note || '',
          image: marker.image || '',
          collected: collectedSet.has(marker.id),
          items: subItems,
        };

    fetch('/__smt/preview', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    }).catch(function () {});
  }

  // Toolbar & bottombar bindings
  document.getElementById('dragArea').addEventListener('mousedown', function (e) {
    if (e.button === 0) sendCmd('start_drag');
  });

  const btnFollow = document.getElementById('btnFollow');
  btnFollow.addEventListener('click', function () {
    autoFollow = !autoFollow;
    btnFollow.classList.toggle('active', autoFollow);
    if (autoFollow && player.active) {
      cam.targetX = player.targetX;
      cam.targetY = player.targetY;
    }
  });

  const btnRotate = document.getElementById('btnRotate');
  btnRotate.addEventListener('click', function () {
    rotateMap = !rotateMap;
    btnRotate.classList.toggle('active', rotateMap);
    if (!rotateMap) cam.targetRot = 0;
  });

  document.getElementById('btnPass').addEventListener('click', function () { sendCmd('toggle_click_through'); });
  document.getElementById('btnExpand').addEventListener('click', function () { sendCmd('toggle_expand'); });
  document.getElementById('btnMin').addEventListener('click', function () { sendCmd('minimize'); });
  document.getElementById('btnClose').addEventListener('click', function () { sendCmd('quit'); });
  document.getElementById('btnRelocate').addEventListener('click', function () { sendCmd('force_relocate'); });
  document.getElementById('btnPack').addEventListener('click', function () { sendCmd('pick_datapack'); });

  const filterDrawer = document.getElementById('filterDrawer');
  const btnFilter = document.getElementById('btnFilter');
  btnFilter.addEventListener('click', function () {
    filterDrawer.hidden = !filterDrawer.hidden;
    btnFilter.classList.toggle('active', !filterDrawer.hidden);
  });
  document.getElementById('btnCloseFilter').addEventListener('click', function () {
    filterDrawer.hidden = true;
    btnFilter.classList.remove('active');
  });
  document.getElementById('chkProvisional').addEventListener('change', function (e) {
    showProvisional = Boolean(e.target.checked);
  });

  const btnHideDone = document.getElementById('btnHideDone');
  btnHideDone.addEventListener('click', function () {
    hideCollected = !hideCollected;
    btnHideDone.classList.toggle('active', hideCollected);
  });

  const btnGuide = document.getElementById('btnGuide');
  btnGuide.addEventListener('click', function () {
    showGuide = !showGuide;
    btnGuide.classList.toggle('active', showGuide);
  });

  document.getElementById('opacitySlider').addEventListener('input', function (e) {
    const val = Number(e.target.value) / 100;
    shell.style.opacity = val.toFixed(2);
  });

  function screenToMap(sx, sy) {
    const cw = canvas.clientWidth;
    const ch = canvas.clientHeight;
    const dx = (sx - cw * 0.5) / cam.zoom;
    const dy = (sy - ch * 0.5) / cam.zoom;
    const c = Math.cos(-cam.rotRad);
    const s = Math.sin(-cam.rotRad);
    return {
      x: cam.x + dx * c - dy * s,
      y: cam.y + dx * s + dy * c,
    };
  }

  function mapToScreen(mx, my) {
    const cw = canvas.clientWidth;
    const ch = canvas.clientHeight;
    const dx = mx - cam.x;
    const dy = my - cam.y;
    const c = Math.cos(cam.rotRad);
    const s = Math.sin(cam.rotRad);
    return {
      x: cw * 0.5 + (dx * c - dy * s) * cam.zoom,
      y: ch * 0.5 + (dx * s + dy * c) * cam.zoom,
    };
  }

  function isMarkerVisible(m) {
    if (!enabledItems.has(m.itemId)) return false;
    if (!showProvisional && m.provisional) return false;
    if (hideCollected && collectedSet.has(m.id)) return false;
    return true;
  }

  function pickMarkerAt(sx, sy) {
    const hitR = 14;
    let best = null;
    let bestD2 = hitR * hitR;
    for (let i = 0; i < markers.length; i++) {
      const m = markers[i];
      if (!isMarkerVisible(m)) continue;
      const sp = mapToScreen(m.mx, m.my);
      const d2 = (sp.x - sx) * (sp.x - sx) + (sp.y - sy) * (sp.y - sy);
      if (d2 <= bestD2) {
        bestD2 = d2;
        best = m;
      }
    }
    return best;
  }

  let hoveredMarker = null;

  canvas.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    isDragging = true;
    movedDuringDrag = false;
    dragStart = { x: e.clientX, y: e.clientY, camX: cam.x, camY: cam.y };
  });

  canvas.addEventListener('mouseleave', function () {
    hoveredMarker = null;
    if (!pinnedMarkerId) {
      pushPreview('hide', null);
    }
  });

  window.addEventListener('mousemove', function (e) {
    const rect = canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;

    if (isDragging) {
      const dx = e.clientX - dragStart.x;
      const dy = e.clientY - dragStart.y;
      if (Math.abs(dx) > 3 || Math.abs(dy) > 3) {
        movedDuringDrag = true;
        if (autoFollow) {
          autoFollow = false;
          btnFollow.classList.remove('active');
        }
      }
      const c = Math.cos(-cam.rotRad);
      const s = Math.sin(-cam.rotRad);
      const mx = (dx * c - dy * s) / cam.zoom;
      const my = (dx * s + dy * c) / cam.zoom;
      cam.x = cam.targetX = dragStart.camX - mx;
      cam.y = cam.targetY = dragStart.camY - my;
      return;
    }

    if (sx < 0 || sy < 0 || sx > rect.width || sy > rect.height) {
      hoveredMarker = null;
      if (!pinnedMarkerId) pushPreview('hide', null);
      return;
    }

    const hit = pickMarkerAt(sx, sy);
    hoveredMarker = hit;
    if (!pinnedMarkerId) {
      if (hit) {
        pushPreview('hover', hit);
      } else {
        pushPreview('hide', null);
      }
    }
  });

  window.addEventListener('mouseup', function (e) {
    if (e.button === 0 && isDragging) {
      isDragging = false;
      if (!movedDuringDrag) {
        const rect = canvas.getBoundingClientRect();
        const sx = e.clientX - rect.left;
        const sy = e.clientY - rect.top;
        if (sx >= 0 && sy >= 0 && sx <= rect.width && sy <= rect.height) {
          const hit = pickMarkerAt(sx, sy);
          if (hit) {
            pinnedMarkerId = hit.id;
            pushPreview('pin', hit);
          } else if (pinnedMarkerId) {
            pinnedMarkerId = null;
            pushPreview('hide', null);
          }
        }
      }
    }
  });

  canvas.addEventListener('contextmenu', function (e) {
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const hit = pickMarkerAt(e.clientX - rect.left, e.clientY - rect.top);
    if (hit) {
      if (collectedSet.has(hit.id)) {
        collectedSet.delete(hit.id);
      } else {
        collectedSet.add(hit.id);
      }
      saveProgress();
      if (pinnedMarkerId === hit.id) {
        pushPreview('pin', hit);
      } else if (hoveredMarker && hoveredMarker.id === hit.id) {
        pushPreview('hover', hit);
      }
    }
  });

  canvas.addEventListener('wheel', function (e) {
    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const before = screenToMap(sx, sy);
    const factor = e.deltaY < 0 ? 1.16 : 1 / 1.16;
    cam.zoom = Math.max(0.18, Math.min(3.5, cam.zoom * factor));
    if (!autoFollow) {
      const after = screenToMap(sx, sy);
      cam.x += before.x - after.x;
      cam.y += before.y - after.y;
      cam.targetX = cam.x;
      cam.targetY = cam.y;
    }
  }, { passive: false });

  function resizeCanvas() {
    const dpr = window.devicePixelRatio || 1;
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (w > 0 && h > 0 && (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr))) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
  }

  function lerpAngle(a, b, t) {
    let diff = ((b - a + 180) % 360 + 360) % 360 - 180;
    return a + diff * t;
  }

  function render() {
    resizeCanvas();
    const dpr = window.devicePixelRatio || 1;
    const cw = canvas.clientWidth;
    const ch = canvas.clientHeight;

    if (player.active) {
      player.x += (player.targetX - player.x) * 0.55;
      player.y += (player.targetY - player.y) * 0.55;
      player.headingDeg = lerpAngle(player.headingDeg, player.targetHeading, 0.55);
      if (autoFollow && !isDragging) {
        cam.targetX = player.x;
        cam.targetY = player.y;
        cam.targetRot = rotateMap ? (-player.headingDeg * Math.PI) / 180 : 0;
      }
    }
    if (!isDragging) {
      cam.x += (cam.targetX - cam.x) * 0.55;
      cam.y += (cam.targetY - cam.y) * 0.55;
    }
    let rotDiff = cam.targetRot - cam.rotRad;
    while (rotDiff > Math.PI) rotDiff -= Math.PI * 2;
    while (rotDiff < -Math.PI) rotDiff += Math.PI * 2;
    cam.rotRad += rotDiff * 0.5;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d131d';
    ctx.fillRect(0, 0, cw, ch);

    ctx.save();
    ctx.translate(cw * 0.5, ch * 0.5);
    ctx.rotate(cam.rotRad);
    ctx.scale(cam.zoom, cam.zoom);
    ctx.translate(-cam.x, -cam.y);
      if (mapReady) {
      ctx.drawImage(mapImg, 0, 0, MAP_W, MAP_H);
    }
    // Draw dashed gold rumor range box if hovered
    if (hoveredMarker && hoveredMarker.rangeBox) {
      const rb = hoveredMarker.rangeBox;
      ctx.save();
      ctx.strokeStyle = 'rgba(250, 204, 21, 0.9)';
      ctx.fillStyle = 'rgba(250, 204, 21, 0.14)';
      ctx.lineWidth = 2 / cam.zoom;
      ctx.setLineDash([6 / cam.zoom, 4 / cam.zoom]);
      ctx.fillRect(rb.x1, rb.y1, rb.x2 - rb.x1, rb.y2 - rb.y1);
      ctx.strokeRect(rb.x1, rb.y1, rb.x2 - rb.x1, rb.y2 - rb.y1);
      ctx.restore();
    }
    ctx.restore();

    const viewRadius = Math.hypot(cw, ch) * 0.55 / cam.zoom + 40;
    for (let i = 0; i < markers.length; i++) {
      const m = markers[i];
      if (!isMarkerVisible(m)) continue;
      if (Math.abs(m.mx - cam.x) > viewRadius || Math.abs(m.my - cam.y) > viewRadius) continue;

      const done = collectedSet.has(m.id);
      const sp = mapToScreen(m.mx, m.my);
      if (sp.x < -20 || sp.y < -20 || sp.x > cw + 20 || sp.y > ch + 20) continue;

      const meta = itemMeta.get(m.itemId);
      const isHovered = hoveredMarker && hoveredMarker.id === m.id;
      const r = isHovered ? 12 : 10;

      ctx.save();
      ctx.globalAlpha = done ? 0.32 : 0.95;
      ctx.beginPath();
      ctx.arc(sp.x, sp.y, r, 0, Math.PI * 2);
      ctx.fillStyle = 'rgba(12, 18, 28, 0.85)';
      ctx.fill();
      ctx.lineWidth = isHovered ? 2 : 1.3;
      ctx.strokeStyle = done ? '#64748b' : (meta ? meta.color : '#FFC107');
      ctx.stroke();

      const ic = meta && iconImages.get(meta.icon);
      if (ic && ic.complete && ic.naturalWidth > 0) {
        const ir = r * 1.35;
        ctx.drawImage(ic, sp.x - ir * 0.5, sp.y - ir * 0.5, ir, ir);
      }
      ctx.restore();
    }

    if (player.active) {
      const pp = mapToScreen(player.x, player.y);
      const drawAngle = (player.headingDeg * Math.PI) / 180 + cam.rotRad;
      ctx.save();
      ctx.translate(pp.x, pp.y);
      ctx.rotate(drawAngle);

      ctx.beginPath();
      ctx.moveTo(0, 0);
      ctx.arc(0, 0, 28, -Math.PI * 0.72, -Math.PI * 0.28);
      ctx.closePath();
      ctx.fillStyle = 'rgba(56, 189, 248, 0.26)';
      ctx.fill();

      ctx.beginPath();
      ctx.arc(0, 0, 7, 0, Math.PI * 2);
      ctx.fillStyle = 'rgba(15, 23, 42, 0.92)';
      ctx.fill();
      ctx.lineWidth = 2;
      ctx.strokeStyle = '#38bdf8';
      ctx.stroke();

      ctx.beginPath();
      ctx.moveTo(0, -10);
      ctx.lineTo(5, 4);
      ctx.lineTo(0, 1);
      ctx.lineTo(-5, 4);
      ctx.closePath();
      ctx.fillStyle = '#facc15';
      ctx.fill();
      ctx.restore();
    }

    // Off-screen nearest uncollected marker edge indicator (O(N) ~0.03ms)
    if (showGuide && player.active) {
      let nearest = null;
      let bestDistSq = Infinity;
      for (let i = 0; i < markers.length; i++) {
        const m = markers[i];
        if (collectedSet.has(m.id)) continue;
        if (!isMarkerVisible(m)) continue;
        const d2 = (m.mx - player.x) * (m.mx - player.x) + (m.my - player.y) * (m.my - player.y);
        if (d2 < bestDistSq) {
          bestDistSq = d2;
          nearest = m;
        }
      }
      if (nearest) {
        const sp = mapToScreen(nearest.mx, nearest.my);
        const pad = 12;
        const offScreen = sp.x < pad || sp.x > cw - pad || sp.y < pad || sp.y > ch - pad;
        if (offScreen) {
          const cx = cw * 0.5;
          const cy = ch * 0.5;
          const dx = sp.x - cx;
          const dy = sp.y - cy;
          const ang = Math.atan2(dy, dx);
          const margin = 22;
          const tx = Math.abs(dx) > 1e-3 ? ((dx > 0 ? cw - margin : margin) - cx) / dx : Infinity;
          const ty = Math.abs(dy) > 1e-3 ? ((dy > 0 ? ch - margin : margin) - cy) / dy : Infinity;
          const t = Math.min(Math.abs(tx), Math.abs(ty));
          const ex = cx + dx * t;
          const ey = cy + dy * t;

          ctx.save();
          ctx.translate(ex, ey);
          // Outer badge
          ctx.beginPath();
          ctx.arc(0, 0, 12, 0, Math.PI * 2);
          ctx.fillStyle = 'rgba(15, 23, 42, 0.92)';
          ctx.fill();
          ctx.lineWidth = 1.6;
          ctx.strokeStyle = '#facc15';
          ctx.stroke();

          // Category icon inside badge
          const meta = itemMeta.get(nearest.itemId);
          const ic = meta && iconImages.get(meta.icon);
          if (ic && ic.complete && ic.naturalWidth > 0) {
            ctx.drawImage(ic, -7, -7, 14, 14);
          }

          // Directional pointer outside badge
          ctx.save();
          ctx.rotate(ang);
          ctx.beginPath();
          ctx.moveTo(19, 0);
          ctx.lineTo(13, -4.5);
          ctx.lineTo(13, 4.5);
          ctx.closePath();
          ctx.fillStyle = '#facc15';
          ctx.fill();
          ctx.restore();
          ctx.restore();
        }
      }
    }

    ctx.restore();
    requestAnimationFrame(render);
  }

  const statusDot = document.getElementById('statusDot');
  const statusText = document.getElementById('statusText');
  const btnExpand = document.getElementById('btnExpand');
  const btnPass = document.getElementById('btnPass');

  let tickCount = 0;
  function pollPose() {
    fetch('/__smt/pose')
      .then(function (r) { return r.json(); })
      .then(function (d) {
        statusDot.className = 'dot ' + (d.status || 'waiting');
        btnExpand.textContent = d.expanded ? '收起' : '展开';
        btnPass.classList.toggle('active', Boolean(d.click_through));

        if (d.status === 'tracking') {
          statusText.textContent = Math.round(d.latency_ms) + 'ms';
          if (!player.active) {
            player.x = player.targetX = d.px_x;
            player.y = player.targetY = d.px_y;
            cam.x = cam.targetX = d.px_x;
            cam.y = cam.targetY = d.px_y;
          }
          player.active = true;
          player.targetX = d.px_x;
          player.targetY = d.px_y;
          player.targetHeading = d.heading_deg || 0;
        } else if (d.status === 'paused') {
          statusText.textContent = '已暂停';
        } else {
          statusText.textContent = d.window_found ? '定位中...' : '等待游戏';
        }
      })
      .catch(function () {})
      .finally(function () {
        tickCount++;
        if (tickCount % 10 === 0) {
          syncProgressFromServer();
        }
        if (pinnedMarkerId && tickCount % 6 === 0) {
          fetch('/__smt/preview').then(function (r) { return r.json(); }).then(function (pv) {
            if (pv.mode === 'hide') {
              pinnedMarkerId = null;
              lastPreviewKey = 'hide';
            }
          }).catch(function () {});
        }
        setTimeout(pollPose, 50);
      });
  }

  initPackData();
  syncProgressFromServer();
  requestAnimationFrame(render);
  setTimeout(pollPose, 200);
})();
