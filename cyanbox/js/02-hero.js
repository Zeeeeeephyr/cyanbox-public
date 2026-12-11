    /* ---------------------------------------------------------------
       4. VIEW 1: 1917 HERO INTERACTIVE ASCII MATRIX + RIPPLE WAVES
       --------------------------------------------------------------- */
    const heroSection = document.getElementById('heroSection');
    const heroCanvas = document.getElementById('heroCanvas');
    const heroCtx = heroCanvas.getContext('2d');
    const heroVideo = document.getElementById('heroVideo');
    const heroPosterImg = document.getElementById('heroPosterImg');
    const heroSampleCanvas = document.createElement('canvas');
    const heroSampleCtx = heroSampleCanvas.getContext('2d', { willReadFrequently: true });
    let heroW = 0, heroH = 0, heroVideoReady = false, heroPosterReady = false;

    const ASCII_GLYPHS = ['.', ':', '*', '+', 'Z', 'A', 'X', '1', '0', '$', '&', '%', '#', '@'];
    const RIPPLE_SCRAMBLE = ['@', '#', '%', '&', '$', '0', '1', 'X', 'A', 'Z', '+', '*', ':', '.'];
    const heroRipples = [];
    let lastMoveRippleAt = 0;

    function spawnHeroRipple(clientX, clientY, strong = false) {
      if (state.currentView !== 'portal') return;
      const rect = heroCanvas.getBoundingClientRect();
      const x = clientX - rect.left;
      const y = clientY - rect.top;
      heroRipples.push({
        x, y,
        born: performance.now(),
        dur: strong ? 1500 : 1050,
        speed: strong ? 440 : 320,
        width: strong ? 56 : 42,
        amp: strong ? 1.25 : 0.72
      });
      if (heroRipples.length > 14) heroRipples.shift();
    }

    heroSection.addEventListener('pointermove', e => {
      const now = performance.now();
      if (now - lastMoveRippleAt > 48) {
        lastMoveRippleAt = now;
        spawnHeroRipple(e.clientX, e.clientY, false);
      }
    });
    heroSection.addEventListener('pointerdown', e => {
      spawnHeroRipple(e.clientX, e.clientY, true);
    });

    heroVideo.addEventListener('canplay', () => {
      heroVideoReady = true;
      heroVideo.play().catch(() => {});
    });
    heroPosterImg.addEventListener('load', () => { heroPosterReady = true; });
    if (heroPosterImg.complete && heroPosterImg.naturalWidth > 0) heroPosterReady = true;

    function resizeHeroCanvas() {
      if (state.currentView !== 'portal') return;
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      heroW = window.innerWidth; heroH = window.innerHeight;
      heroCanvas.width = Math.max(1, Math.floor(heroW * dpr));
      heroCanvas.height = Math.max(1, Math.floor(heroH * dpr));
      heroCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }
    window.addEventListener('resize', resizeHeroCanvas);

    function drawProcedural1917(ctx, w, h, t) {
      const zoom = 1 + Math.pow(Math.sin(((t % 12) / 12) * Math.PI), 1.4) * 1.35;
      ctx.fillStyle = '#040404'; ctx.fillRect(0, 0, w, h);
      ctx.save(); ctx.translate(w * 0.6, h * 0.36); ctx.scale(zoom, zoom); ctx.translate(-w * 0.6, -h * 0.36);
      const spot = ctx.createRadialGradient(w * 0.56, h * 0.38, w * 0.04, w * 0.56, h * 0.44, w * 0.62);
      spot.addColorStop(0, '#f5f5f5'); spot.addColorStop(0.35, '#8c8c8c'); spot.addColorStop(1, '#040404');
      ctx.fillStyle = spot; ctx.fillRect(0, 0, w, h);
      const ox = w * 0.54, oy = h * 0.66;
      ctx.fillStyle = '#070707';
      ctx.fillRect(ox - w * 0.04, oy - h * 0.22, w * 0.09, h * 0.25);
      ctx.beginPath(); ctx.arc(ox + 2, oy - h * 0.27, h * 0.045, 0, Math.PI * 2); ctx.fill();
      ctx.lineWidth = Math.max(7, h * 0.04); ctx.lineCap = 'round'; ctx.strokeStyle = '#050505';
      ctx.beginPath(); ctx.moveTo(ox + w * 0.03, oy - h * 0.21); ctx.quadraticCurveTo(ox + w * 0.12, oy - h * 0.28, ox + w * 0.21, oy - h * 0.36); ctx.stroke();
      ctx.restore();
    }

    const HERO_ASCII_RAMP = [' ', '.', ':', '-', '=', '+', '*', 'X', 'A', 'Z', '0', '1', '#', '%', '@'];
    let heroLastT = 0;
    let heroLastSampleT = 0;
    let cachedHeroLum = null;
    let cachedCols = 0;
    let cachedRows = 0;

    function renderHeroFrame(now) {
      requestAnimationFrame(renderHeroFrame);
      if (state.currentView !== 'portal' || !heroW || !heroH) return;
      if (now - heroLastT < 16) return;
      heroLastT = now;
      const t = now * 0.001;
      const cell = heroW < 640 ? 16 : 18;
      const cols = Math.ceil(heroW / cell), rows = Math.ceil(heroH / cell);
      if (heroSampleCanvas.width !== cols || heroSampleCanvas.height !== rows) {
        heroSampleCanvas.width = cols; heroSampleCanvas.height = rows;
        cachedHeroLum = new Float32Array(cols * rows);
        cachedCols = cols; cachedRows = rows;
        heroLastSampleT = 0;
      }

      for (let i = heroRipples.length - 1; i >= 0; i--) {
        if (now - heroRipples[i].born > heroRipples[i].dur) heroRipples.splice(i, 1);
      }

      // Throttle video-to-ASCII luminance sampling to ~9 FPS (110ms) to eliminate random shimmer
      if (!cachedHeroLum || cachedCols !== cols || cachedRows !== rows || now - heroLastSampleT >= 110) {
        heroLastSampleT = now;
        const cycle = (t % 14) / 14;
        const zoom = 1 + Math.pow(Math.sin(cycle * Math.PI), 1.35) * 0.65;
        if (heroVideoReady && heroVideo.readyState >= 2) {
          heroSampleCtx.save();
          heroSampleCtx.translate(cols * 0.54, rows * 0.32);
          heroSampleCtx.scale(zoom, zoom);
          heroSampleCtx.translate(-cols * 0.54, -rows * 0.32);
          heroSampleCtx.drawImage(heroVideo, 0, 0, cols, rows);
          heroSampleCtx.restore();
        } else if (heroPosterReady) {
          heroSampleCtx.save();
          heroSampleCtx.translate(cols * 0.54, rows * 0.32);
          heroSampleCtx.scale(zoom, zoom);
          heroSampleCtx.translate(-cols * 0.54, -rows * 0.32);
          heroSampleCtx.drawImage(heroPosterImg, 0, 0, cols, rows);
          heroSampleCtx.restore();
        } else {
          drawProcedural1917(heroSampleCtx, cols, rows, t);
        }
        const img = heroSampleCtx.getImageData(0, 0, cols, rows).data;
        for (let i = 0, n = cols * rows; i < n; i++) {
          const idx = i * 4;
          cachedHeroLum[i] = (img[idx] * 0.299 + img[idx + 1] * 0.587 + img[idx + 2] * 0.114) / 255;
        }
      }

      heroCtx.fillStyle = '#000000'; heroCtx.fillRect(0, 0, heroW, heroH);
      heroCtx.font = `700 ${cell}px "JetBrains Mono", monospace`;
      heroCtx.textAlign = 'center'; heroCtx.textBaseline = 'middle';

      const activeRipples = heroRipples.map(rp => {
        const ageSec = (now - rp.born) * 0.001;
        const progress = (now - rp.born) / rp.dur;
        return {
          x: rp.x, y: rp.y,
          radius: ageSec * rp.speed,
          invW2: 1 / (rp.width * rp.width),
          power: rp.amp * (1 - progress) * (1 - progress)
        };
      });

      for (let y = 0; y < rows; y++) {
        for (let x = 0; x < cols; x++) {
          const lum = cachedHeroLum[y * cols + x];
          const basePx = x * cell + cell * 0.5;
          const basePy = y * cell + cell * 0.5;

          let dispX = 0, dispY = 0, waveEnergy = 0;
          for (let r = 0; r < activeRipples.length; r++) {
            const rp = activeRipples[r];
            const dx = basePx - rp.x;
            const dy = basePy - rp.y;
            const dist = Math.hypot(dx, dy);
            const diff = dist - rp.radius;
            const envelope = Math.exp(-(diff * diff) * rp.invW2) * rp.power;
            if (envelope > 0.025 && dist > 1) {
              const push = envelope * 18;
              dispX += (dx / dist) * push;
              dispY += (dy / dist) * push;
              waveEnergy += envelope;
            }
          }

          const v = Math.max(0, Math.min(1, lum * 1.08 + waveEnergy * 0.42));
          if (v < 0.065) continue;

          let ch;
          if (waveEnergy > 0.16) {
            const scrambleIdx = Math.abs(Math.floor(x * 3 + y * 5 + t * 24 + waveEnergy * 19)) % RIPPLE_SCRAMBLE.length;
            ch = RIPPLE_SCRAMBLE[scrambleIdx];
          } else {
            const glyphIdx = Math.min(HERO_ASCII_RAMP.length - 1, Math.floor(v * HERO_ASCII_RAMP.length));
            ch = HERO_ASCII_RAMP[glyphIdx];
          }
          if (ch === ' ') continue;

          const alpha = Math.min(1, 0.22 + v * 0.74 + waveEnergy * 0.35);
          heroCtx.fillStyle = `rgba(255,255,255,${alpha.toFixed(2)})`;
          heroCtx.fillText(ch, basePx + dispX, basePy + dispY);
        }
      }
    }
    resizeHeroCanvas();
    requestAnimationFrame(renderHeroFrame);

