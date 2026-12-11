    /* ---------------------------------------------------------------
       6. VIEW 2: HALOFLUX SPINNING TELEMETRY ENGINE (Ryder191 Port)
       --------------------------------------------------------------- */
    const HaloEngine = (function () {
      const TAU = Math.PI * 2, rnd = Math.random;
      const rr = (a, b) => a + rnd() * (b - a);
      const pick = a => a[(rnd() * a.length) | 0];
      const gauss = () => (rnd() + rnd() + rnd() - 1.5) / 1.5;
      const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
      const normA = a => ((a + Math.PI) % TAU + TAU) % TAU - Math.PI;
      const hash = x => { const s = Math.sin(x * 12.9898) * 43758.5453; return s - Math.floor(s); };
      const easeIO = t => t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
      const easeOX = t => t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
      const FONT = '"JetBrains Mono", Consolas, monospace';

      const stage = document.getElementById('haloStage');
      let S = stage.getContext('2d');
      const S_MAIN = S;
      let DPR = Math.min(window.devicePixelRatio || 1, 2);
      let W = 0, H = 0, cx = 0, cy = 0, R = 0, RO = 0, RMAX = 0, thV = 0, thS = 0;
      let webBase, webLayers = [], layerEnv = [0, 0, 0], trailC, glowC, laneC, farC;
      let curves = [], runners = [], comets = [], slots = [], wedges = [], pulses = [], hazes = [], flares = [], flyers = [], flyBands = [];
      let GR = {}, webRot = 0, ringRot = 0, OSTEP = 0.0038, T = 0;
      const GS = 3, FS = 0.5, RING_SC = 2.2;
      const HAS_FILTER = 'filter' in S;
      const rot = { from: 0, to: 0, t: 1, dur: 1, hold: 0, ease: easeIO };

      const C = {
        tempo: 1.6, camera: 1, camZoom: 0.9, glow: 0.9, scan: 1,
        ringSpeed: 2.0, ringPause: 1.0, ringWidth: 1.2, rimBright: 1.4, rimWidth: 1.2, dataFlicker: 1.0,
        webBright: 0.95, webPulseBase: 0.14, webPulseAmp: 0.78, webSpin: 1.0,
        runnerCount: 360, runnerBright: 0.85, runnerWidth: 1.0, runnerSpeed: 0.85, runnerVariety: 0.6,
        cometPerBeat: 1.8, cometBurst: 6, cometTrickle: 1.1, cometLines: 1, cometWidth: 1, cometBright: 1, cometGlow: 1.0, cometSpeed: 0.9, cometFollow: 1,
        beamBright: 1.35, beamBounce: 1.5, beamLen: 1.35, beamWidth: 0.85, dashBright: 1.4,
        hazeCount: 14, hazeBright: 1.1, flyerCount: 1.5, flyerBright: 1.5, flyerWidth: 1.15, flyerSpeed: 1.6,
        burstRate: 2.0, burstSize: 1.5, burstBright: 1.6, flareRate: 2.0,
        rimDensity: 1.1, depthBlur: 1.0, depthDim: 0.7, parallax: 0.45
      };

      const TUNER_SPEC = [
        ['tempo', '节拍速率', 0.4, 2.5, 0.05],
        ['camera', '自动运镜', 0, 1, 1],
        ['camZoom', '推近幅度', 0, 1.8, 0.05],
        ['ringSpeed', '圆环转速', 0, 3, 0.1],
        ['beamBright', '外围光束', 0, 2.5, 0.1],
        ['runnerCount', '内网脉冲', 20, 720, 20],
        ['scan', '扫描线', 0, 1, 1]
      ];

      function isLight() { return state.hudTheme === 'light'; }
      function pal() {
        return isLight() ? {
          bg: '#E8EAED', ringFill: '#DFE2E7', webGrad0: '#E2E5EA', webGrad1: '#D5D9E0',
          ink: '15,23,42', accentA: '2,132,199', accentB: '190,24,93', accentC: '15,118,110', rim: '15,23,42',
          comp: 'source-over', chkLine: 'rgba(15,23,42,0.55)', chkDot: '#0284C7', dim: '#526071', fg: '#0F172A'
        } : {
          bg: '#000000', ringFill: '#040506', webGrad0: '#0f1014', webGrad1: '#050608',
          ink: '235,238,245', accentA: '196,182,244', accentB: '240,166,198', accentC: '152,224,207', rim: '240,242,248',
          comp: 'lighter', chkLine: 'rgba(230,233,238,0.55)', chkDot: '#ffffff', dim: '#71717a', fg: '#f4f4f5'
        };
      }

      function mkd(w, h, d) {
        const c = document.createElement('canvas');
        c.width = Math.max(1, Math.ceil(w * d)); c.height = Math.max(1, Math.ceil(h * d));
        c.x = c.getContext('2d'); c.x.setTransform(d, 0, 0, d, 0, 0);
        return c;
      }
      function fitPanelCanvas(c) {
        const r = c.getBoundingClientRect();
        if (r.width < 4 || r.height < 4) return c;
        c.width = Math.max(1, Math.round(r.width * DPR)); c.height = Math.max(1, Math.round(r.height * DPR));
        const x = c.getContext('2d'); x.setTransform(DPR, 0, 0, DPR, 0, 0);
        c.w = r.width; c.h = r.height; c.x = x;
        return c;
      }

      const PATTERN = [0.5, 0.25, 0.25, 0.5, 0.5, 0.75, 0.25, 0.25, 0.25, 1.0];
      let beatT = 0.3, beatI = 0, sinceBeat = 9, beatN = 0, env = 0;
      function updateBeat(dt) {
        beatT -= dt; sinceBeat += dt;
        if (beatT <= 0) { beatT += PATTERN[beatI++ % PATTERN.length] * 0.92 / C.tempo; sinceBeat = 0; beatN++; onBeat(); }
        env = Math.exp(-sinceBeat * 4.5);
      }

      const zf = z => 1 + (z - 1) * C.camZoom;
      const cam = { x: 0, y: 0, z: 1 };
      let shots = [], shotI = 0, shotT = 0, camPhase = 'hold', camFrom = null;
      function buildShots() {
        const P = (a, r) => ({ x: cx + Math.cos(a) * r, y: cy + Math.sin(a) * r });
        const mid = (R + RO) / 2;
        shots = [
          { x: W / 2, y: H / 2, z: 1, hold: 4.2 },
          { ...P(-thS * 0.42, mid), z: 2.15, hold: 3.1 },
          { ...P(0.04, RO + (RMAX - RO) * 0.28), z: 1.55, hold: 3.0 },
          { x: W / 2, y: H / 2, z: 1, hold: 2.8 },
          { ...P(0.2, R * 0.78), z: 1.8, hold: 3.0 },
          { ...P(thS * 0.44, mid + 8), z: 2.4, hold: 2.8 }
        ];
        shotI = 0; shotT = 0; camPhase = 'hold'; Object.assign(cam, shots[0]);
      }
      function clampCam() {
        const hw = W / (2 * cam.z), hh = H / (2 * cam.z);
        cam.x = Math.max(hw, Math.min(W - hw, cam.x)); cam.y = Math.max(hh, Math.min(H - hh, cam.y));
      }
      function updateCam(dt) {
        if (!C.camera) { cam.x = W / 2; cam.y = H / 2; cam.z = 1; return; }
        shotT += dt;
        const cur = shots[shotI], nxt = shots[(shotI + 1) % shots.length];
        if (camPhase === 'hold') {
          const k = shotT / cur.hold;
          cam.x = cur.x; cam.y = cur.y + (cur.z > 1 ? Math.sin(k * Math.PI) * 5 : 0);
          cam.z = zf(cur.z) * (1 + 0.045 * k * C.camZoom);
          if (shotT >= cur.hold) { camPhase = 'move'; shotT = 0; camFrom = { ...cam }; }
        } else {
          const dur = 2.1, e = easeIO(Math.min(1, shotT / dur));
          const lz = Math.log(camFrom.z) + (Math.log(zf(nxt.z)) - Math.log(camFrom.z)) * e;
          let z = Math.exp(lz);
          if (camFrom.z > 1.2 && zf(nxt.z) > 1.2) z *= 1 - 0.36 * Math.sin(Math.PI * e);
          cam.z = Math.max(1, z);
          cam.x = camFrom.x + (nxt.x - camFrom.x) * e;
          cam.y = camFrom.y + (nxt.y - camFrom.y) * e;
          if (shotT >= dur) { shotI = (shotI + 1) % shots.length; camPhase = 'hold'; shotT = 0; }
        }
        clampCam();
      }
      function camT(ctx, d) { ctx.setTransform(d * cam.z, 0, 0, d * cam.z, d * (W / 2 - cam.x * cam.z), d * (H / 2 - cam.y * cam.z)); }
      function camTk(ctx, d, k) {
        const z = 1 + (cam.z - 1) * k, x = W / 2 + (cam.x - W / 2) * k, y = H / 2 + (cam.y - H / 2) * k;
        ctx.setTransform(d * z, 0, 0, d * z, d * (W / 2 - x * z), d * (H / 2 - y * z));
      }
      const toScreen = (x, y) => ({ x: (x - cam.x) * cam.z + W / 2, y: (y - cam.y) * cam.z + H / 2 });
      const qpt = (cv, t) => { const u = 1 - t; return { x: u * u * cv.p0.x + 2 * u * t * cv.c.x + t * t * cv.p1.x, y: u * u * cv.p0.y + 2 * u * t * cv.c.y + t * t * cv.p1.y }; };

      function buildWeb() {
        const P = pal(), size = 2 * R + 4, d = Math.min(DPR, 1.5);
        webBase = mkd(size, size, d); webLayers = [0, 1, 2].map(() => mkd(size, size, d));
        const all = [webBase, ...webLayers];
        all.forEach(c => c.x.translate(R + 2, R + 2));
        const b = webBase.x;
        b.beginPath(); b.arc(0, 0, R, 0, TAU);
        const g = b.createRadialGradient(0, 0, R * 0.2, 0, 0, R);
        g.addColorStop(0, P.webGrad0); g.addColorStop(1, P.webGrad1);
        b.fillStyle = g; b.fill();
        all.forEach(c => { c.x.save(); c.x.beginPath(); c.x.arc(0, 0, R, 0, TAU); c.x.clip(); });
        curves = [];
        const N = Math.min(1600, Math.round(750 + (W * H) / 1150));
        for (let i = 0; i < N; i++) {
          const a1 = rnd() * TAU, a2 = a1 + rr(0.6, Math.PI * 1.4);
          const p0 = { x: Math.cos(a1) * R, y: Math.sin(a1) * R }, p1 = { x: Math.cos(a2) * R, y: Math.sin(a2) * R };
          const cr = Math.sqrt(rnd()) * R * 0.9, ca = rnd() * TAU, c = { x: Math.cos(ca) * cr, y: Math.sin(ca) * cr };
          curves.push({ p0, c, p1 });
          const layer = rnd() < 0.7 ? -1 : (rnd() * 3) | 0;
          const x = layer < 0 ? b : webLayers[layer].x;
          const al = Math.min(1, (layer < 0 ? 0.04 + Math.pow(rnd(), 3) * 0.25 : 0.1 + Math.pow(rnd(), 2) * 0.32) * C.webBright);
          const k = rnd();
          x.strokeStyle = k < 0.06 ? `rgba(${P.accentB},${al})` : k < 0.14 ? `rgba(${P.accentA},${al})` : `rgba(${P.ink},${al})`;
          x.lineWidth = rr(0.4, 1.05);
          x.beginPath(); x.moveTo(p0.x, p0.y); x.quadraticCurveTo(c.x, c.y, p1.x, p1.y); x.stroke();
        }
        all.forEach(c => c.x.restore());
      }

      function newRunner(init) {
        const cv = pick(curves), t = init ? rnd() : 0, p = qpt(cv, t), k = rnd();
        const mode = rnd() > C.runnerVariety ? 1 : k < 0.3 ? 0 : k < 0.65 ? 1 : k < 0.85 ? 0 : 2;
        const sp = mode === 1 ? rr(0.1, 0.3) : mode === 2 ? rr(0.08, 0.15) : rr(0.06, 0.24);
        return { cv, t, sp, mode, px: p.x, py: p.y, b: rnd() < 0.12 };
      }

      function spawnComet() {
        const lines = [], n = Math.max(2, Math.round((7 + (rnd() * 9 | 0)) * C.cometLines));
        if (rnd() < 0.6) {
          const rad = R * rr(0.55, 0.9), a0 = rr(-thV, thV) * 0.85, span = rr(0.35, 0.85) * (rnd() < 0.5 ? -1 : 1), gap = rr(2.5, 4.2) * C.cometWidth;
          for (let k = 0; k < n; k++) lines.push({ arc: true, r: rad - k * gap + gauss() * 0.6, a0: a0 + gauss() * 0.01, span });
        } else {
          const ang = rr(-thV, thV) * 0.8, oa = ang + rr(-1.3, 1.3), orad = R * rr(0.25, 0.75);
          const o = { x: Math.cos(oa) * orad, y: Math.sin(oa) * orad };
          const spread = rr(0.08, 0.22) * C.cometWidth, bend = rr(0.2, 0.48) * (rnd() < 0.5 ? -1 : 1);
          for (let i = 0; i < n; i++) {
            const ta = ang + (i / n - 0.5) * spread, p1 = { x: Math.cos(ta) * (R - 2), y: Math.sin(ta) * (R - 2) };
            const p0 = { x: o.x + gauss() * 9, y: o.y + gauss() * 9 }, mx = (p0.x + p1.x) / 2, my = (p0.y + p1.y) / 2, dx = p1.x - p0.x, dy = p1.y - p0.y;
            lines.push({ p0, c: { x: mx - dy * bend + gauss() * 7, y: my + dx * bend + gauss() * 7 }, p1 });
          }
        }
        comets.push({ lines, life: 0, hit: false, rot0: ringRot, dur: rr(0.4, 0.82) / C.cometSpeed, win: rr(0.22, 0.38), glow: rnd() < 0.4, tint: rnd() < 0.18 });
      }
      const cpt = (l, t) => { if (!l.arc) return qpt(l, t); const r = l.r + (R - 2 - l.r) * t * t, a = l.a0 + l.span * t; return { x: Math.cos(a) * r, y: Math.sin(a) * r }; };
      function strokeComet(ctx, c, t0, t1, steps) {
        ctx.beginPath();
        for (const l of c.lines) for (let s = 0; s <= steps; s++) {
          const p = cpt(l, t0 + (t1 - t0) * (s / steps));
          s ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y);
        }
        ctx.stroke();
      }

      let strandLayers = [];
      function makeProfile(n) {
        const prof = []; let v = rr(0.45, 1), run = 0;
        for (let k = 0; k < n; k++) {
          if (run-- <= 0) { v = clamp(v + gauss() * 0.4, 0.22, 1); run = 2 + (rnd() * 5 | 0); }
          prof.push(clamp(v + gauss() * 0.07, 0.18, 1));
        }
        return prof;
      }
      function makeStrandLayer(stepDeg, rotK, lumK, lw, lenK, solidK, cover, nMin, nMax, brightP, dyn = 'soft') {
        const step = stepDeg * Math.PI / 180, nb = Math.floor(TAU / step), ws = [], count = Math.round(nb * cover / ((nMin + nMax) / 2));
        for (let j = 0; j < count; j++) {
          const n = nMin + (rnd() * (nMax - nMin) | 0), bright = rnd() < brightP;
          ws.push({
            i0: (rnd() * nb) | 0, n, base: rr(0.35, 1), len: rr(0.1, 0.5), kick: 0,
            ph: rnd() * TAU, ph2: rnd() * TAU, f1: rr(0.22, 0.6), f2: rr(0.8, 1.7),
            lum: bright ? rr(0.75, 1) : rr(0.16, 0.55), tint: rnd() < 0.5 ? 1 : 0,
            lwK: rnd() < 0.2 ? rr(1.35, 2.0) : rr(0.6, 1.15), lenS: rr(0.6, 1.25),
            prof: makeProfile(n), pf: Array.from({ length: n }, () => rr(1, 4)), pp: Array.from({ length: n }, () => rnd() * TAU),
            ds: Array.from({ length: n }, () => rnd()), dsp: rr(0.7, 1.8), flow: 0
          });
        }
        return { step, rotK, lumK, lw, lenK, solidK, wedges: ws, off: rnd() * TAU, dyn };
      }
      function newFlyBand() { return { a: rr(-thS, thS), w: rr(0.01, 0.05), life: rr(2, 6) }; }
      function newFlyer(init) {
        const a = (rnd() < 0.5 && flyBands.length ? pick(flyBands).a + gauss() * 0.03 : rr(-thS, thS)) - ringRot;
        return { a, len: 20 + Math.pow(rnd(), 2) * 260, r: init ? rr(RO, RMAX) : RO + rr(0, 25), sp: rr(260, 880), lw: rnd() < 0.08 ? 1.4 : 0.7, lv: rnd() < 0.12 ? 1 : 0, tint: rnd() < 0.22 ? 1 : 0, burst: false };
      }
      function spawnFlyBurst() {
        const a = rr(-thS, thS) * 0.95, n = Math.max(1, Math.round((12 + (rnd() * 20 | 0)) * C.burstSize)), spread = rr(0.01, 0.045);
        const sp = rr(450, 1100), len = rr(70, 280), r0 = RO + rr(0, 8), tint = rnd() < 0.3 ? 1 : 0, lv = rnd() < 0.45 ? 2 : 1;
        for (let i = 0; i < n; i++) flyers.push({ a: a + (i / n - 0.5) * spread - ringRot, len: len * rr(0.7, 1.15), r: r0 - rr(0, len * 0.35), sp, lw: 1, lv, tint, burst: true });
      }
      function initFlyers() {
        flyBands = Array.from({ length: 7 }, newFlyBand);
        flyers = Array.from({ length: Math.round(Math.min(440, 200 + W * 0.16) * C.flyerCount) }, () => newFlyer(true));
      }
      function buildOuter() {
        strandLayers = [
          makeStrandLayer(0.24, 0.45, 0.32, 0.55, 1.15, 0.9, 1.0, 18, 70, 0.2),
          makeStrandLayer(0.18, 0.75, 0.58, 0.8, 1.05, 0.7, 0.85, 14, 56, 0.28),
          makeStrandLayer(0.14, 1.0, 1.0, 1.0, 1.0, 0.5, 0.7, 12, 48, 0.32),
          makeStrandLayer(0.45, 1.0, 0.5, 1.8, 0.8, 0.6, 0.35, 4, 16, 0.3),
          makeStrandLayer(0.14, 1.0, 0.85, 1.0, 1.0, 0.5, 0.52, 14, 56, 0.32, 'bounce')
        ];
        wedges = strandLayers[2].wedges.concat(strandLayers[4].wedges);
        hazes = []; flares = []; GR = {};
        const mkG = (stops, r1) => { const g = S.createRadialGradient(cx, cy, RO, cx, cy, r1); stops.forEach(s => g.addColorStop(s[0], s[1])); return g; };
        if (isLight()) {
          GR.s0 = mkG([[0, 'rgba(15,23,42,0.85)'], [0.35, 'rgba(51,65,85,0.55)'], [1, 'rgba(100,116,139,0.18)']], RMAX * 0.95);
          GR.s1 = mkG([[0, 'rgba(2,132,199,0.9)'], [0.3, 'rgba(14,165,233,0.6)'], [1, 'rgba(56,189,248,0.16)']], RMAX * 0.95);
          GR.s2 = mkG([[0, 'rgba(15,118,110,0.88)'], [0.3, 'rgba(20,184,166,0.55)'], [1, 'rgba(45,212,191,0.15)']], RMAX * 0.95);
        } else {
          GR.s0 = mkG([[0, 'rgba(248,248,255,1)'], [0.35, 'rgba(228,226,242,.8)'], [1, 'rgba(190,190,214,.3)']], RMAX * 0.95);
          GR.s1 = mkG([[0, 'rgba(240,236,255,1)'], [0.3, 'rgba(196,182,244,.82)'], [1, 'rgba(160,140,228,.3)']], RMAX * 0.95);
          GR.s2 = mkG([[0, 'rgba(225,245,242,1)'], [0.3, 'rgba(176,214,210,.8)'], [1, 'rgba(140,180,186,.3)']], RMAX * 0.95);
        }
        for (let i = 0; i < 10; i++) spawnHaze(true);
        initFlyers();
      }
      function spawnHaze(init) {
        const k = rnd();
        hazes.push({ a: rr(-thS, thS) - ringRot, w: rr(0.02, 0.14), len: rr(0.35, 1), cur: init ? rr(0.2, 0.8) : 0, age: init ? rr(0, 0.5) : 0, life: rr(0.35, 1.4), alpha: rr(0.12, 0.36), tint: k < 0.55 ? 0 : k < 0.85 ? 1 : 2 });
      }
      function spawnFlare(a) { flares.push({ a: a == null ? rr(-thS, thS) * 0.95 - ringRot : a, w: rr(0.006, 0.04), len: rr(18, 95), age: 0, life: rr(0.2, 0.55), alpha: rr(0.6, 1) }); }
      function buildLanes() {
        const P = pal(); laneC = mkd(W, H, DPR); const x = laneC.x;
        for (let i = 0; i < 480; i++) {
          const a = rr(-thS, thS), r0 = RO + 4, r1 = rr(RO + 60, RMAX * 0.8);
          x.strokeStyle = `rgba(${P.ink},${rr(0.012, 0.035)})`; x.lineWidth = rr(0.5, 1);
          x.beginPath(); x.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0); x.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1); x.stroke();
        }
      }

      function rimW() { return Math.max(3, (RO - R) * 0.065 * C.rimWidth); }
      function ringMove() {
        const r = rnd(); let d, dur, ease;
        if (r < 0.22) { d = rr(1.1, 2.0); dur = rr(0.7, 1.0); ease = easeIO; }
        else if (r < 0.64) { d = rr(0.14, 0.48); dur = rr(0.18, 0.38); ease = easeOX; }
        else { d = rr(0.05, 0.18); dur = rr(0.3, 0.6); ease = easeIO; }
        if (rnd() < 0.08) d = -d * 0.5; d *= C.ringSpeed;
        Object.assign(rot, { from: ringRot, to: ringRot + d, t: 0, dur, ease, hold: rr(0.04, 0.4) * C.ringPause });
      }
      function flashSlotAt(ang) {
        let best = null, bd = 9;
        for (const s of slots) { const d = Math.abs(normA(s.a + ringRot - ang)); if (d < bd) { bd = d; best = s; } }
        if (best && bd < 0.08) best.flash = Math.max(best.flash, 0.8);
      }
      function updateRing(dt) {
        if (rot.t < rot.dur) { rot.t += dt; ringRot = rot.from + (rot.to - rot.from) * rot.ease(Math.min(1, rot.t / rot.dur)); }
        else { rot.hold -= dt; ringRot += 0.02 * dt; }
      }
      function buildCards() {
        slots = []; const band = RO - R, mid = R + band * 0.42; let a = 0;
        while (a < TAU - 0.03) {
          const hpx = rr(16, 60), da = hpx / mid, gap = rr(3, 9) / mid;
          slots.push({ a: a + da / 2, da, hpx, c: null, flash: 0 }); a += da + gap;
        }
        Object.assign(rot, { from: 0, to: 0, t: 1, dur: 1, hold: 0 });
      }

      const HEAD = ['MICROVM', 'KIRI', 'WUYUAN', 'DISK/IO', 'A10 GPU', 'WORKERD', 'KOMODO', 'TINYAUTH', 'GOGS', 'CLAMAV'];
      const KEYS = ['cpu%', 'vram', 'load', 'mbps', 'iops', 'disk', 'pid', 'rtt'];
      const rgba = (t, a) => `rgba(${t[0]},${t[1]},${t[2]},${a})`;
      function renderSlot(s) {
        const TINTS_DARK = [[232, 234, 240], [196, 184, 246], [168, 222, 214], [240, 166, 198]];
        const TINTS_LIGHT = [[15, 23, 42], [2, 132, 199], [15, 118, 110], [190, 24, 93]];
        const band = RO - R, h = s.hpx;
        const c = document.createElement('canvas');
        c.width = Math.ceil(band * RING_SC); c.height = Math.ceil((h + 2) * RING_SC);
        const x = c.getContext('2d'); x.scale(RING_SC, RING_SC); x.textBaseline = 'top';
        const RB = rimW(), dz0 = RB + 6, dz1 = band * 0.72, tint = pick(isLight() ? TINTS_LIGHT : TINTS_DARK);
        x.font = `700 4.3px ${FONT}`; x.fillStyle = rgba(tint, 0.92); x.fillText(pick(HEAD), dz0, 2);
        x.fillStyle = rgba(tint, 0.3); x.fillRect(dz0, 7.6, dz1 - dz0, 0.5);
        x.font = `500 3.5px ${FONT}`;
        for (let yy = 10; yy < h - 4; yy += 5) {
          x.fillStyle = rgba(tint, 0.55); x.fillText(pick(KEYS), dz0, yy);
          x.fillStyle = rgba(tint, 0.92); x.fillText(rr(10, 99).toFixed(1), dz0 + 22, yy);
          x.fillStyle = rgba(tint, 0.22); x.fillRect(dz0 + 40, yy + 1, Math.max(8, dz1 - dz0 - 44), 1.4);
          x.fillStyle = rgba(tint, 0.78); x.fillRect(dz0 + 40, yy + 1, Math.max(4, (dz1 - dz0 - 44) * rnd()), 1.4);
        }
        s.c = c;
      }

      function updateOuter(dt) {
        for (let i = pulses.length - 1; i >= 0; i--) { const p = pulses[i]; p.c += p.v * dt; p.life -= dt; if (p.life <= 0) pulses.splice(i, 1); }
        for (const Lr of strandLayers) {
          const rotA = ringRot * Lr.rotK + Lr.off;
          for (const w of Lr.wedges) {
            const am = normA((w.i0 + w.n / 2) * Lr.step + rotA);
            w.vis = Math.abs(am) < thS + 0.2; w.flow += dt * w.dsp * (0.45 + 2.2 * env);
            if (!w.vis) { w.len *= 0.98; continue; }
            let p = 0;
            for (const pl of pulses) { const f = Math.min(1, pl.life / 0.5) * Math.min(1, (pl.L - pl.life) / 0.15 + 0.3); p += pl.amp * f * Math.exp(-(((am - pl.c) / pl.w) ** 2)); }
            const tgt = Math.min(1.02, (w.base * 0.45 + p * 0.7 + w.kick * 0.55) * w.lenS);
            w.kick *= Math.exp(-dt * 2.0);
            w.len += (tgt - w.len) * Math.min(1, 5 * dt);
          }
        }
        for (let i = hazes.length - 1; i >= 0; i--) { const h = hazes[i]; h.age += dt; h.cur += (h.len - h.cur) * Math.min(1, 9 * dt); if (h.age > h.life + 0.6) hazes.splice(i, 1); }
        if (hazes.length < C.hazeCount && rnd() < 0.25) spawnHaze(false);
        for (let i = flares.length - 1; i >= 0; i--) { flares[i].age += dt; if (flares[i].age > flares[i].life) flares.splice(i, 1); }
        if (rnd() < 0.06 * C.flareRate) spawnFlare();
        const k = (0.7 + 0.9 * env) * C.flyerSpeed;
        for (let i = flyers.length - 1; i >= 0; i--) { const f = flyers[i]; f.r += f.sp * dt * k; if (f.r - f.len > RMAX) { if (f.burst) flyers.splice(i, 1); else flyers[i] = newFlyer(false); } }
      }

      const EDGE_A = [0.28, 0.62, 1];
      function drawStrands(Lr, collect) {
        const span = RMAX - RO - 20, r0 = RO + 3, rotA = ringRot * Lr.rotK + Lr.off;
        S.lineCap = 'butt';
        for (const w of Lr.wedges) {
          if (!w.vis) continue;
          const L = w.len * span * Lr.lenK * C.beamLen; if (L < 3) continue;
          const a0 = normA(w.i0 * Lr.step + rotA), a1 = a0 + w.n * Lr.step;
          if (a1 < -thS - 0.03 || a0 > thS + 0.03) continue;
          const alpha = Math.min(1, w.lum * Lr.lumK * (0.3 + 0.7 * Math.min(1, w.len * 1.8)) * C.beamBright * (Lr.dyn === 'bounce' ? C.beamBounce : 1));
          if (alpha < 0.005) continue;
          const paths = [new Path2D(), new Path2D(), new Path2D()];
          for (let k = 0; k < w.n; k++) {
            const a = a0 + (k + 0.5) * Lr.step, ca = Math.cos(a), sa = Math.sin(a);
            const edge = Math.sin(Math.PI * (k + 0.5) / w.n), b = edge < 0.38 ? 0 : edge < 0.72 ? 1 : 2;
            const l = L * w.prof[k] * (0.5 + 0.5 * Math.sqrt(edge));
            const solid = l * Lr.solidK;
            paths[b].moveTo(cx + ca * r0, cy + sa * r0); paths[b].lineTo(cx + ca * (r0 + solid), cy + sa * (r0 + solid));
            if (collect && l - solid > 6) {
              const ph = (w.flow + w.ds[k]) % 1, s0 = solid + (l - solid) * ph, s1 = Math.min(l, s0 + 4 + (l - solid) * 0.2);
              if (s1 > s0) collect.dash.push(ca, sa, s0, s1, alpha * EDGE_A[b]);
            }
          }
          S.strokeStyle = GR['s' + w.tint]; S.lineWidth = Lr.lw * w.lwK * C.beamWidth;
          for (let b = 0; b < 3; b++) { S.globalAlpha = alpha * EDGE_A[b]; S.stroke(paths[b]); }
        }
      }
      function drawFlyers(bursts) {
        const P = pal(); S.strokeStyle = `rgba(${P.ink},0.65)`; S.lineWidth = 0.85 * C.flyerWidth; S.beginPath();
        for (const f of flyers) {
          if (f.burst !== bursts) continue;
          const a = normA(f.a + ringRot); if (a < -thS - 0.05 || a > thS + 0.05) continue;
          const r0 = Math.max(RO + 3, f.r - f.len), r1 = f.r; if (r1 <= r0) continue;
          const ca = Math.cos(a), sa = Math.sin(a);
          S.moveTo(cx + ca * r0, cy + sa * r0); S.lineTo(cx + ca * r1, cy + sa * r1);
        }
        S.stroke();
      }
      function drawRing(dt) {
        const P = pal(), band = RO - R;
        S.globalCompositeOperation = 'source-over'; S.save(); S.translate(cx, cy);
        S.beginPath(); S.arc(0, 0, RO, 0, TAU); S.arc(0, 0, R, 0, TAU, true);
        S.fillStyle = P.ringFill; S.fill('evenodd');
        let regen = 1;
        for (const s of slots) {
          const A = s.a + ringRot;
          if (s.flash > 0) s.flash = Math.max(0, s.flash - dt * 2.2);
          const sp = toScreen(cx + Math.cos(A) * (R + band * 0.42), cy + Math.sin(A) * (R + band * 0.42));
          if (sp.x < -140 || sp.x > W + 140 || sp.y < -140 || sp.y > H + 140) continue;
          if (!s.c || (regen > 0 && rnd() < 0.02)) { renderSlot(s); regen--; }
          S.save(); S.rotate(A); S.drawImage(s.c, R, -(s.hpx + 2) / 2, band, s.hpx + 2); S.restore();
        }
        const RB = rimW();
        const arc = (r, lw, a) => { S.strokeStyle = `rgba(${P.rim},${a})`; S.lineWidth = lw; S.beginPath(); S.arc(0, 0, r, -thV, thV); S.stroke(); };
        arc(R, 1.5, 0.95); arc(R + RB + 3, 0.6, 0.55); arc(RO - RB - 3, 0.6, 0.5); arc(RO, 1.3, 0.9);
        S.restore();
      }

      const chkEl = document.getElementById('haloChk');
      let chkIdx = 0;
      function updateCalloutText() {
        const m = state.metrics;
        const checks = [
          ['算力负载', `${m.cpu.toFixed(1)}% · 负载 ${m.load1.toFixed(2)}`],
          ['GPU', m.gpuAvailable ? `${m.gpuUtil}% · ${m.gpuVramUsed.toFixed(1)}/${m.gpuVramTotal}G` : (m.gpuName || '无 GPU')],
          ['无垣穿透', `${state.wuyuanMode === 'direct2053' ? '直连 2053' : 'CF Tunnel'} · ${m.netThroughput.toFixed(1)}M`],
          ['磁盘 I/O', `已用 ${m.diskPct.toFixed(1)}% · ${m.diskRead}/${m.diskWrite} MB/s`]
        ];
        const pair = checks[chkIdx % checks.length];
        document.getElementById('haloChkK').textContent = pair[0];
        document.getElementById('haloChkV').textContent = pair[1];
      }
      setInterval(() => {
        if (state.currentView !== 'hud' || state.hudActiveMod !== 'overview') return;
        chkEl.style.opacity = '0';
        setTimeout(() => { chkIdx++; updateCalloutText(); chkEl.style.opacity = '1'; }, 300);
      }, 3400);

      function drawCallout() {
        const P = pal(), a = -thS * 0.3;
        const anchor = toScreen(cx + Math.cos(a) * (RO + 28), cy + Math.sin(a) * (RO + 28));
        const box = toScreen(cx + Math.cos(a) * (RO + 28) + 115, cy + Math.sin(a) * (RO + 28) - 36);
        const bx = Math.min(W - 200, Math.max(10, box.x)), by = Math.min(H - 60, Math.max(16, box.y));
        chkEl.style.transform = `translate(${bx}px,${by}px)`;
        S.setTransform(DPR, 0, 0, DPR, 0, 0);
        S.strokeStyle = P.chkLine; S.lineWidth = 0.85;
        S.beginPath(); S.moveTo(anchor.x, anchor.y); S.lineTo(bx, by + 14); S.stroke();
        S.fillStyle = P.chkDot; S.fillRect(anchor.x - 1.5, anchor.y - 1.5, 3, 3);
      }

      function onBeat() {
        if (rot.t >= rot.dur && rot.hold <= 0) ringMove();
        const n = Math.round((beatN % 4 === 0 ? C.cometBurst : C.cometPerBeat) * rr(0.6, 1.3));
        for (let i = 0; i < n; i++) setTimeout(() => { if (state.currentView === 'hud') spawnComet(); }, i * rr(30, 85));
        layerEnv[(rnd() * 3) | 0] = 1;
        const dir = rnd() < 0.5 ? 1 : -1;
        pulses.push({ c: dir > 0 ? -thS - 0.15 : thS + 0.15, v: dir * rr(0.7, 1.5), w: rr(0.08, 0.25), amp: rr(0.5, 0.95), life: rr(1.2, 1.9), L: 0 });
        pulses.forEach(p => p.L || (p.L = p.life));
        const nb = Math.round((beatN % 4 === 0 ? 3 : 1) * C.burstRate);
        for (let i = 0; i < nb; i++) setTimeout(() => { if (state.currentView === 'hud') spawnFlyBurst(); }, i * rr(20, 90));
        for (let i = 0; i < 3; i++) { const w = pick(wedges); if (w) w.kick = rr(0.4, 1); }
        for (let i = 0; i < 3; i++) if (slots.length) pick(slots).c = null;
      }

      function drawStage(dt) {
        if (!W || !H) return;
        const P = pal();
        updateBeat(dt); updateCam(dt); updateOuter(dt);
        if (rnd() < dt * C.cometTrickle) spawnComet();
        webRot += dt * (0.03 + env * 0.12) * C.webSpin;
        updateRing(dt);
        for (let k = 0; k < 3; k++) layerEnv[k] *= Math.exp(-dt * 2.2);

        S.setTransform(DPR, 0, 0, DPR, 0, 0);
        S.globalCompositeOperation = 'source-over'; S.globalAlpha = 1;
        S.fillStyle = P.bg; S.fillRect(0, 0, W, H);

        const G = glowC.x; G.setTransform(1, 0, 0, 1, 0, 0); G.clearRect(0, 0, glowC.width, glowC.height);
        camT(G, 1 / GS); G.globalCompositeOperation = P.comp;

        camTk(S, DPR, 1 - 0.1 * C.parallax);
        S.save(); S.translate(cx, cy); S.rotate(webRot);
        const ws = 2 * R + 4; S.drawImage(webBase, -R - 2, -R - 2, ws, ws);
        S.globalCompositeOperation = P.comp;
        webLayers.forEach((c, k) => { S.globalAlpha = Math.min(1, C.webPulseBase + C.webPulseAmp * layerEnv[k]); S.drawImage(c, -R - 2, -R - 2, ws, ws); });
        S.globalAlpha = 1;

        const tx = trailC.x, surge = 0.5 + 2.4 * env;
        while (runners.length < C.runnerCount) runners.push(newRunner(true));
        if (runners.length > C.runnerCount) runners.length = Math.max(0, Math.round(C.runnerCount));
        tx.globalCompositeOperation = 'destination-out'; tx.fillStyle = `rgba(0,0,0,${0.05 + env * 0.05})`; tx.fillRect(0, 0, ws, ws);
        tx.globalCompositeOperation = 'source-over'; tx.save(); tx.translate(R + 2, R + 2); tx.lineCap = 'round';
        for (let i = 0; i < runners.length; i++) {
          const r = runners[i]; r.t += dt * C.runnerSpeed * (r.mode === 1 ? r.sp * surge : r.sp);
          if (r.t >= 1) { runners[i] = newRunner(false); continue; }
          const p = qpt(r.cv, r.t);
          tx.strokeStyle = r.b ? `rgba(${P.accentB},0.85)` : `rgba(${P.ink},0.72)`; tx.lineWidth = 0.9 * C.runnerWidth;
          tx.beginPath(); tx.moveTo(r.px, r.py); tx.lineTo(p.x, p.y); tx.stroke();
          r.px = p.x; r.py = p.y;
        }
        tx.restore(); S.drawImage(trailC, -R - 2, -R - 2, ws, ws); S.restore();

        camT(S, DPR);
        S.save(); S.translate(cx, cy); S.globalCompositeOperation = P.comp; S.lineCap = 'round';
        for (let i = comets.length - 1; i >= 0; i--) {
          const c = comets[i]; c.life += dt;
          const p = easeIO(Math.min(1, c.life / c.dur)), head = Math.min(1, p * (1 + c.win)), tail = Math.max(0, p * (1 + c.win) - c.win);
          const fade = c.life > c.dur ? Math.max(0, 1 - (c.life - c.dur) / 0.25) : 1;
          if (fade <= 0) { comets.splice(i, 1); continue; }
          const cr = C.cometFollow ? ringRot - c.rot0 : 0;
          if (head >= 1 && !c.hit) { c.hit = true; const pe = cpt(c.lines[c.lines.length >> 1], 1); flashSlotAt(Math.atan2(pe.y, pe.x) + cr); }
          S.save(); S.rotate(cr);
          S.strokeStyle = `rgba(${c.tint ? P.accentA : P.ink},${Math.min(1, 0.7 * fade * C.cometBright)})`; S.lineWidth = 1.3;
          strokeComet(S, c, tail, head, 14);
          S.restore();
        }
        S.restore();

        S.globalCompositeOperation = P.comp; S.drawImage(laneC, 0, 0, W, H);
        const col = { dash: [], tip: [] };
        drawStrands(strandLayers[0], null); drawStrands(strandLayers[2], col); drawStrands(strandLayers[4], col);
        drawFlyers(false); drawFlyers(true);
        drawRing(dt);

        if (!isLight()) {
          S.setTransform(DPR, 0, 0, DPR, 0, 0); S.globalCompositeOperation = 'lighter';
          if (HAS_FILTER) S.filter = 'blur(6px)';
          S.globalAlpha = Math.min(1, 0.8 * C.glow); S.drawImage(glowC, 0, 0, glowC.width * GS, glowC.height * GS);
          if (HAS_FILTER) S.filter = 'none';
        }
        S.globalAlpha = 1; S.globalCompositeOperation = 'source-over';
        drawCallout();
      }

      const cAdv = document.getElementById('haloAdv'), cDiff = document.getElementById('haloDiff'), cVal = document.getElementById('haloVal'), cIdx = document.getElementById('haloIdx');
      let advP = [], valBuf = [[], [], []];
      const IDX = Array.from({ length: 10 }, () => Array.from({ length: 24 }, () => rnd()));
      const flow = (x, y) => Math.sin(x * 0.035 + T * 0.6) * Math.cos(y * 0.05 - T * 0.4) * Math.PI + Math.sin((x + y) * 0.01 + T * 0.2);

      function drawBottomCanvases(dt) {
        const P = pal();
        if (cAdv.w && cAdv.h) {
          const x = cAdv.x, w = cAdv.w, h = cAdv.h;
          const m = state.metrics;
          const netRate = (m.netRxMBs || 0) + (m.netTxMBs || 0);
          const spd = Math.min(90, 12 + netRate * 8);
          x.fillStyle = isLight() ? 'rgba(223,226,231,0.3)' : 'rgba(8,9,12,0.25)'; x.fillRect(0, 0, w, h);
          x.strokeStyle = `rgba(${P.ink},0.72)`; x.lineWidth = 0.85; x.beginPath();
          for (const p of advP) {
            const a = flow(p.x, p.y), nx = p.x + Math.cos(a) * spd * dt, ny = p.y + Math.sin(a) * spd * dt;
            x.moveTo(p.x, p.y); x.lineTo(nx + Math.cos(a) * 2, ny + Math.sin(a) * 2);
            p.x = nx; p.y = ny; p.l -= dt;
            if (p.l < 0 || p.x < 0 || p.x > w || p.y < 0 || p.y > h) { p.x = rnd() * w; p.y = rnd() * h; p.l = rr(1, 3.5); }
          }
          x.stroke();
          x.fillStyle = isLight() ? 'rgba(232,234,237,0.8)' : 'rgba(8,9,12,0.75)';
          x.fillRect(0, h - 14, w, 14);
          x.font = `700 8px ${FONT}`; x.fillStyle = P.fg; x.textBaseline = 'middle';
          x.fillText(`${m.netIface || 'eth0'} ↓${(m.netRxMBs || 0).toFixed(2)} ↑${(m.netTxMBs || 0).toFixed(2)} MB/s`, 2, h - 7);
        }
        if (cDiff.w && cDiff.h) {
          const x = cDiff.x, w = cDiff.w, h = cDiff.h; x.clearRect(0, 0, w, h);
          const m = state.metrics;
          const wMB = m.diskWrite || 0;
          const actCols = Math.min(22, Math.max(1, Math.round(wMB * 2) + 1));
          const cols = 22, rows = 8, cw = w / cols, ch = (h - 14) / rows;
          for (let j = 0; j < rows; j++) for (let i = 0; i < cols; i++) {
            const active = i < actCols || (wMB > 0.05 && i === ((T * 7) | 0) % cols && j % 2 === 0);
            const v = active ? (0.45 + 0.35 * Math.sin(i * 0.4 + T * 1.4) * Math.cos(j * 0.5)) : 0.12;
            const g = isLight() ? (215 - v * 150) | 0 : (v * 200 + 18) | 0;
            x.fillStyle = (active && wMB > 0.1 && i === ((T * 7) | 0) % cols) ? `rgba(${P.accentB},0.88)` : `rgb(${g},${g},${g + 6})`;
            x.fillRect(i * cw + 0.5, j * ch + 0.5, cw - 1.2, ch - 1.2);
          }
          x.font = `700 8px ${FONT}`; x.fillStyle = P.fg; x.textBaseline = 'middle';
          x.fillText(`写入 ${wMB.toFixed(2)} MB/s · 读取 ${(m.diskRead || 0).toFixed(2)} MB/s`, 2, h - 7);
        }
        if (cVal.w && cVal.h) {
          const x = cVal.x, w = cVal.w, h = cVal.h; x.clearRect(0, 0, w, h);
          const lw = 48, n = Math.floor((w - lw) / 2), names = ['CPU%', 'MEM%', 'GPU%'], m = state.metrics;
          const vals = [(m.cpu / 100 - 0.5) * 1.4, (m.memUsed / m.memTotal - 0.5) * 1.4, (m.gpuUtil / 100 - 0.5) * 1.4];
          vals.forEach((v, k) => { valBuf[k].push(v); while (valBuf[k].length > n) valBuf[k].shift(); });
          x.font = `700 8px ${FONT}`; x.textBaseline = 'middle'; const rh = h / 3;
          for (let k = 0; k < 3; k++) {
            const yc = rh * k + rh / 2; x.fillStyle = P.dim; x.fillText(names[k], 0, yc);
            x.strokeStyle = `rgba(${P.ink},0.16)`; x.lineWidth = 1; x.beginPath(); x.moveTo(lw, yc); x.lineTo(w, yc); x.stroke();
            x.strokeStyle = k === 2 ? `rgb(${P.accentC})` : k === 1 ? `rgb(${P.accentB})` : P.fg;
            x.lineWidth = 1.25; x.beginPath();
            valBuf[k].forEach((v, i) => { const px = lw + i * 2, py = yc - v * rh * 0.42; i ? x.lineTo(px, py) : x.moveTo(px, py); });
            x.stroke();
          }
        }
        if (cIdx.w && cIdx.h) {
          const x = cIdx.x, w = cIdx.w, h = cIdx.h; x.clearRect(0, 0, w, h);
          x.font = `600 7px ${FONT}`; x.textBaseline = 'middle';
          const mounts = (state.metrics.diskMounts && state.metrics.diskMounts.length)
            ? state.metrics.diskMounts.slice(0, 8)
            : [{ mount: '/', pct: state.metrics.diskPct || 0 }];
          const lx = 44, rx = 34, rows = mounts.length, cols = 20, cw = (w - lx - rx) / cols, ch = h / Math.max(1, rows);
          for (let j = 0; j < rows; j++) {
            const mp = mounts[j];
            const pct = Math.max(0, Math.min(100, Number(mp.pct || 0)));
            const filled = Math.round((pct / 100) * cols);
            const label = String(mp.mount || '/').slice(0, 7);
            x.fillStyle = P.dim; x.fillText(label, 0, j * ch + ch / 2);
            for (let i = 0; i < cols; i++) {
              x.fillStyle = i < filled
                ? (pct > 85 ? `rgb(${P.accentB})` : `rgba(${P.ink},0.65)`)
                : `rgba(${P.ink},0.14)`;
              x.fillRect(lx + i * cw, j * ch + 1, cw - 1, Math.max(2, ch - 2));
            }
            x.fillStyle = P.dim; x.fillText(`${pct.toFixed(0)}%`, w - rx + 4, j * ch + ch / 2);
          }
        }
      }

      const feedEl = document.getElementById('haloFeed'), codeEl = document.getElementById('haloCode'), routesEl = document.getElementById('haloRoutes'), agentsEl = document.getElementById('haloAgents');
      function renderMiniRoutesAndAgents() {
        if (feedEl) {
          const evs = (state.events || []).slice(0, 6);
          feedEl.innerHTML = evs.length
            ? evs.map(ev => `<div class="whitespace-nowrap truncate"><span style="color:var(--hud-dim)">${escapeHtml((ev.time || '').slice(11, 19) || 'LIVE')}</span> <span style="color:var(--hud-teal);font-weight:700">[${escapeHtml(ev.cat || 'SYS')}]</span> <span style="color:var(--hud-text)">${escapeHtml(ev.msg || '')}</span></div>`).join('')
            : '<div style="color:var(--hud-dim)">暂无系统事件日志</div>';
        }
        if (codeEl) {
          const writes = state.metrics.activeWrites || [];
          codeEl.innerHTML = writes.length
            ? writes.slice(0, 6).map((w, idx) => `<div class="whitespace-nowrap truncate"><span style="color:var(--hud-dim)">${String(idx + 1).padStart(2, '0')}</span> <span style="color:var(--hud-teal)">${escapeHtml(w.proc || 'io')}</span> <span style="color:var(--hud-white)">${escapeHtml(w.target || w.path || '')}</span></div>`).join('')
            : '<div style="color:var(--hud-dim)">当前无活跃下载或文件写入连接</div>';
        }
        if (routesEl) {
          const repos = (state.gitRepos || []).slice(0, 6);
          routesEl.innerHTML = '<span style="color:var(--hud-dim)">仓库</span><span style="color:var(--hud-dim)">分支</span><span style="color:var(--hud-dim)">构建</span><span style="color:var(--hud-dim)">状态</span>' +
            (repos.length
              ? repos.map(r => {
                  const rname = String(r.name || 'repo').includes('/') ? String(r.name).split('/').pop() : String(r.name || 'repo');
                  return `<span class="truncate" style="color:var(--hud-white)">${escapeHtml(rname)}</span><span style="color:var(--hud-teal)">${escapeHtml(r.branch || 'main')}</span><span style="color:var(--hud-pink)">${escapeHtml(r.lastAction || 'GIT')}</span><span style="color:var(--hud-white)">${escapeHtml(r.status || '就绪')}</span>`;
                }).join('')
              : '<span class="col-span-4" style="color:var(--hud-dim)">暂无 Git 仓库</span>');
        }
        if (agentsEl) {
          const instItems = (state.instances || []).slice(0, 4).map(i => `
            <div class="flex items-center justify-between gap-2 truncate">
              <span class="truncate" style="color:var(--hud-white)">${escapeHtml(i.name)}</span>
              <span style="color:${i.status === 'running' ? 'var(--hud-teal)' : 'var(--hud-dim)'}">${i.status === 'running' ? `:${i.primaryPort || '-'}` : '停止'}</span>
            </div>`);
          const portItems = (state.metrics.listeningPorts || []).slice(0, 4).map(p => `
            <div class="flex items-center justify-between gap-2 truncate">
              <span class="truncate" style="color:var(--hud-dim)">${escapeHtml(p.proc || 'svc')}</span>
              <span style="color:var(--hud-white)">:${p.port}</span>
            </div>`);
          const combined = instItems.concat(portItems);
          agentsEl.innerHTML = combined.length ? combined.join('') : '<div class="col-span-2" style="color:var(--hud-dim)">暂无在线实例或监听端口</div>';
        }
      }

      function buildTuner() {
        const root = document.getElementById('haloTunerControls');
        root.innerHTML = TUNER_SPEC.map(([k, label, min, max, step]) => `
          <div><div class="flex justify-between mb-1"><span>${label}</span><span id="tv-${k}">${C[k]}</span></div>
          <input type="range" data-tk="${k}" min="${min}" max="${max}" step="${step}" value="${C[k]}" class="w-full accent-sky-500 cursor-pointer" /></div>
        `).join('');
        root.querySelectorAll('input[type=range]').forEach(inp => inp.addEventListener('input', () => {
          const k = inp.dataset.tk; C[k] = parseFloat(inp.value); document.getElementById('tv-' + k).textContent = C[k];
          if (k === 'scan') document.getElementById('haloStageWrap').classList.toggle('scan-on', !!C.scan);
        }));
      }
      document.getElementById('haloTunerToggle').addEventListener('click', () => document.getElementById('haloTunerDrawer').classList.toggle('hidden'));
      document.getElementById('haloTunerClose').addEventListener('click', () => document.getElementById('haloTunerDrawer').classList.add('hidden'));

      function resize() {
        const r = stage.getBoundingClientRect(); if (r.width < 20 || r.height < 20) return;
        DPR = Math.min(window.devicePixelRatio || 1, 2); W = r.width; H = r.height;
        stage.width = Math.ceil(W * DPR); stage.height = Math.ceil(H * DPR);
        cx = W * 0.08; cy = H * 0.5; R = Math.max(H * 0.76, W * 0.28); RO = R + Math.max(85, Math.min(220, H * 0.28, W * 0.12)) * C.ringWidth;
        RMAX = Math.hypot(W - cx, H / 2) + 60; thV = Math.asin(Math.min(1, (H / 2 + 60) / R)); thS = Math.asin(Math.min(1, (H / 2 + 40) / RO));
        buildWeb(); buildLanes(); buildCards(); buildOuter();
        trailC = mkd(2 * R + 4, 2 * R + 4, Math.min(DPR, 1.5));
        farC = document.createElement('canvas'); farC.width = Math.ceil(W * FS); farC.height = Math.ceil(H * FS); farC.x = farC.getContext('2d');
        glowC = document.createElement('canvas'); glowC.width = Math.ceil(W / GS); glowC.height = Math.ceil(H / GS); glowC.x = glowC.getContext('2d');
        runners = []; for (let i = 0; i < C.runnerCount; i++) runners.push(newRunner(true));
        comets = []; pulses = []; buildShots();
        [cAdv, cDiff, cVal, cIdx].forEach(fitPanelCanvas);
        advP = Array.from({ length: 200 }, () => ({ x: rnd() * (cAdv.w || 200), y: rnd() * (cAdv.h || 80), l: rnd() * 3 }));
        renderMiniRoutesAndAgents();
      }

      let last = performance.now();
      function loop(now) {
        requestAnimationFrame(loop);
        if (state.currentView !== 'hud' || state.hudActiveMod !== 'overview') { last = now; return; }
        const dt = Math.min(0.05, (now - last) / 1000); last = now; T += dt;
        drawStage(dt); drawBottomCanvases(dt);
      }

      buildTuner(); updateCalloutText();
      window.addEventListener('resize', () => { if (state.currentView === 'hud' && state.hudActiveMod === 'overview') resize(); });
      requestAnimationFrame(loop);

      return { resize, rebuildTheme: () => { if (W && H) { buildWeb(); buildLanes(); slots.forEach(s => s.c = null); buildOuter(); } }, refreshMeta: renderMiniRoutesAndAgents };
    })();
    window.HaloEngine = HaloEngine;
