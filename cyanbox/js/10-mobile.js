    /* ---------------------------------------------------------------
       9. VIEW 3: XIAOMI HYPEROS & CIRNO + INTERACTIVE DRAG LIQUID GLASS DOCK
       --------------------------------------------------------------- */
    const MOB_TABS = ['overview', 'instances', 'ops', 'settings'];
    let isDockDragging = false;

    function resetTabButtonMagnify(activeTab) {
      document.querySelectorAll('.mob-tab-btn').forEach(btn => {
        const active = btn.dataset.mobTab === activeTab;
        btn.style.transform = active ? 'scale(1.06)' : 'scale(1)';
        btn.classList.toggle('text-[#1677FF]', active);
        btn.classList.toggle('text-zinc-600', !active);
      });
    }

    function applyMagnifyAtLensCenter(centerNorm) {
      const btns = document.querySelectorAll('.mob-tab-btn');
      btns.forEach((btn, idx) => {
        const slotCenter = (idx + 0.5) / 4;
        const dist = Math.abs(centerNorm - slotCenter);
        const prox = Math.max(0, 1 - dist / 0.25);
        const scale = 1 + prox * 0.16;
        btn.style.transform = `scale(${scale.toFixed(3)})`;
        const isHot = prox > 0.45;
        btn.classList.toggle('text-[#1677FF]', isHot);
        btn.classList.toggle('text-zinc-600', !isHot);
      });
    }

    window.updateLiquidDockLens = function (immediate) {
      const idx = Math.max(0, MOB_TABS.indexOf(state.mobTab));
      const nav = document.getElementById('liquidDockNav');
      const lens = document.getElementById('liquidGlassLens');
      if (!nav || !lens) return;
      const innerW = Math.max(40, nav.clientWidth - 12);
      const targetX = (innerW / 4) * idx;
      if (window.gsap && !immediate) {
        gsap.to(lens, {
          x: targetX, scaleX: 1, scaleY: 1, duration: 0.54, ease: 'elastic.out(1, 0.65)', overwrite: true
        });
      } else {
        if (window.gsap) gsap.set(lens, { x: targetX, scaleX: 1, scaleY: 1 });
        else lens.style.transform = `translateX(${targetX}px)`;
      }
      resetTabButtonMagnify(state.mobTab);
    };

    function initLiquidDockDrag() {
      const nav = document.getElementById('liquidDockNav');
      const lens = document.getElementById('liquidGlassLens');
      if (!nav || !lens) return;
      let pointerId = null;
      let startX = 0;
      let startLensX = 0;
      let lastX = 0;
      let lastT = 0;
      let moved = false;
      let curLensX = 0;

      function getBounds() {
        const innerW = Math.max(40, nav.clientWidth - 12);
        const slotW = innerW / 4;
        return { innerW, slotW, maxX: innerW - slotW };
      }

      nav.addEventListener('pointerdown', e => {
        if (e.button && e.button !== 0) return;
        pointerId = e.pointerId;
        nav.setPointerCapture(pointerId);
        isDockDragging = true;
        moved = false;
        const { slotW } = getBounds();
        const currentIdx = Math.max(0, MOB_TABS.indexOf(state.mobTab));
        startLensX = window.gsap ? Number(gsap.getProperty(lens, 'x')) || (slotW * currentIdx) : (slotW * currentIdx);
        curLensX = startLensX;
        startX = e.clientX;
        lastX = e.clientX;
        lastT = performance.now();
        if (window.gsap) {
          gsap.killTweensOf(lens);
          gsap.to(lens, { scaleX: 1.08, scaleY: 0.94, duration: 0.16, ease: 'power2.out' });
        }
      });

      nav.addEventListener('pointermove', e => {
        if (!isDockDragging || e.pointerId !== pointerId) return;
        const dxTotal = e.clientX - startX;
        if (Math.abs(dxTotal) > 5) moved = true;
        const now = performance.now();
        const dt = Math.max(8, now - lastT);
        const vx = (e.clientX - lastX) / dt;
        lastX = e.clientX;
        lastT = now;

        const { innerW, slotW, maxX } = getBounds();
        curLensX = Math.max(0, Math.min(maxX, startLensX + dxTotal));
        const stretchX = 1.04 + Math.min(0.2, Math.abs(vx) * 0.12);
        const squashY = 0.96 - Math.min(0.1, Math.abs(vx) * 0.06);

        if (window.gsap) {
          gsap.set(lens, { x: curLensX, scaleX: stretchX, scaleY: squashY });
        } else {
          lens.style.transform = `translateX(${curLensX}px) scale(${stretchX}, ${squashY})`;
        }
        applyMagnifyAtLensCenter((curLensX + slotW * 0.5) / innerW);
      });

      function finishDrag(e) {
        if (!isDockDragging || e.pointerId !== pointerId) return;
        isDockDragging = false;
        try { nav.releasePointerCapture(pointerId); } catch (err) {}
        pointerId = null;

        const rect = nav.getBoundingClientRect();
        const { innerW, slotW } = getBounds();
        let targetIdx;
        if (!moved) {
          const relX = Math.max(0, Math.min(innerW, e.clientX - rect.left - 6));
          targetIdx = Math.min(3, Math.max(0, Math.floor(relX / slotW)));
        } else {
          targetIdx = Math.min(3, Math.max(0, Math.round(curLensX / slotW)));
        }
        const targetTab = MOB_TABS[targetIdx] || 'overview';
        window.setMobTab(targetTab);
      }

      nav.addEventListener('pointerup', finishDrag);
      nav.addEventListener('pointercancel', finishDrag);
    }

    function renderMobileConsole() {
      const body = document.getElementById('mobBody');
      if (!body) return;
      const demoBanner = '';
      const runningCnt = state.instances.filter(i => i.status === 'running').length;
      const sgCnt = state.storefrontApp?.sgRules?.length || 4;
      const m = state.metrics;

      if (state.mobTab === 'overview') {
        body.innerHTML = demoBanner + `
          <div class="grid grid-cols-12 gap-3.5">
            <!-- Left Tall Green Status Card (#DDF6E4) -->
            <div class="col-span-6 rounded-3xl bg-[#DDF6E4] p-5 flex flex-col justify-between min-h-[196px] relative overflow-hidden">
              <div>
                <div class="font-display text-lg font-extrabold text-[#111827] leading-snug">运行中 · 锡安匣</div>
                <div class="font-mono text-xs text-emerald-900/75 mt-1.5">Linux 6.8 · AMD64</div>
                <div class="font-mono text-[11px] text-emerald-800/80 mt-1">系统运行正常</div>
              </div>
              <div class="font-mono text-xs font-bold text-emerald-900">${state.wuyuanMode === 'direct2053' ? '50 Mbps 直连' : '~35 Mbps 隧道'}</div>
              <iconify-icon icon="lucide:check-circle-2" class="text-[88px] text-emerald-600/20 absolute -right-2 -bottom-3 pointer-events-none"></iconify-icon>
            </div>

            <!-- Right Stacked Twin White Cards -->
            <div class="col-span-6 flex flex-col gap-3.5">
              <button type="button" onclick="setMobTab('instances')" class="flex-1 rounded-3xl bg-white p-4 text-left shadow-sm flex flex-col justify-between active:scale-[0.98] transition-transform">
                <div class="text-xs font-semibold text-zinc-500">运行实例</div>
                <div class="flex items-baseline justify-between">
                  <span class="font-mono text-2xl font-extrabold text-[#111827] tabular-nums">${runningCnt}</span>
                  <span class="text-xs font-bold text-[#1677FF]">查看 →</span>
                </div>
              </button>
              <button type="button" onclick="switchView('portal')" class="flex-1 rounded-3xl bg-white p-4 text-left shadow-sm flex flex-col justify-between active:scale-[0.98] transition-transform">
                <div class="text-xs font-semibold text-zinc-500">安全组放行</div>
                <div class="flex items-baseline justify-between">
                  <span class="font-mono text-2xl font-extrabold text-[#111827] tabular-nums">${sgCnt}</span>
                  <span class="text-xs font-bold text-zinc-500">规则</span>
                </div>
              </button>
            </div>
          </div>

          <!-- 系统信息 White Card -->
          <div class="rounded-3xl bg-white p-5 shadow-sm space-y-3">
            <div class="flex items-center justify-between">
              <h2 class="font-display text-base font-bold text-[#111827]">系统信息</h2>
              <span class="font-mono text-xs text-[#1677FF] font-semibold">HK-Direct-01</span>
            </div>
            <div class="grid grid-cols-2 gap-3 font-mono text-xs tabular-nums">
              <div class="bg-[#F6F7F9] rounded-2xl p-3">
                <div class="text-zinc-500">计算底座</div>
                <div class="font-bold text-[#111827] mt-0.5">Linux AMD64</div>
              </div>
              <div class="bg-[#F6F7F9] rounded-2xl p-3">
                <div class="text-zinc-500">穿透模式</div>
                <div class="font-bold text-[#111827] mt-0.5">${state.wuyuanMode === 'direct2053' ? 'WuYuan 直连 50M' : 'CF Tunnel ~35M'}</div>
              </div>
              <div class="bg-[#F6F7F9] rounded-2xl p-3">
                <div class="text-zinc-500">CPU / 内存负载</div>
                <div class="font-bold text-[#111827] mt-0.5">${m.cpu.toFixed(1)}% · ${m.memUsed.toFixed(1)}G</div>
              </div>
              <div class="bg-[#F6F7F9] rounded-2xl p-3">
                <div class="text-zinc-500">GPU A10 推理</div>
                <div class="font-bold text-[#111827] mt-0.5">${m.gpuUtil}% · ${m.gpuVramUsed.toFixed(1)}/${m.gpuVramTotal}G</div>
              </div>
            </div>
          </div>

          <!-- 快捷控制 White Card -->
          <div class="rounded-3xl bg-white p-5 shadow-sm space-y-3.5">
            <h2 class="font-display text-base font-bold text-[#111827]">快捷控制</h2>
            <div class="divide-y divide-zinc-100">
              ${[
                ['direct50m', '无垣直连 50M'],
                ['tinyauth', '统一登录保护'],
                ['autoBackup', '自动云端备份'],
                ['clamavRealtime', '病毒实时防护'],
                ['ntfyPush', '安卓消息推送']
              ].map(([key, label]) => `
                <div class="py-3 flex items-center justify-between">
                  <span class="text-sm font-medium text-[#111827]">${label}</span>
                  <button type="button" data-mob-sw="${key}" class="hyper-switch ${state.switches[key] ? 'on' : ''}" aria-pressed="${state.switches[key]}"></button>
                </div>
              `).join('')}
            </div>

            <div class="grid grid-cols-2 gap-2.5 pt-1">
              <button type="button" onclick="openXtermModal('root@zion-core-vm')" class="min-h-[46px] rounded-2xl bg-[#F6F7F9] px-4 py-2.5 flex items-center justify-between text-xs font-bold text-[#111827] active:scale-[0.98]">
                <span>网页 SSH</span><iconify-icon icon="lucide:terminal" class="text-base text-[#1677FF]"></iconify-icon>
              </button>
              <button type="button" onclick="openDbAdminModal('db1')" class="min-h-[46px] rounded-2xl bg-[#F6F7F9] px-4 py-2.5 flex items-center justify-between text-xs font-bold text-[#111827] active:scale-[0.98]">
                <span>可视化数据库</span><iconify-icon icon="lucide:database" class="text-base text-[#1677FF]"></iconify-icon>
              </button>
              <button type="button" onclick="setMobTab('ops')" class="min-h-[46px] rounded-2xl bg-[#F6F7F9] px-4 py-2.5 flex items-center justify-between text-xs font-bold text-[#111827] active:scale-[0.98]">
                <span>进程字典</span><iconify-icon icon="lucide:book-open" class="text-base text-[#1677FF]"></iconify-icon>
              </button>
              <button type="button" onclick="switchView('hud', 'gitci')" class="min-h-[46px] rounded-2xl bg-[#F6F7F9] px-4 py-2.5 flex items-center justify-between text-xs font-bold text-[#111827] active:scale-[0.98]">
                <span>代码与构建</span><iconify-icon icon="lucide:git-branch" class="text-base text-[#1677FF]"></iconify-icon>
              </button>
            </div>
          </div>
        `;
      } else if (state.mobTab === 'instances') {
        body.innerHTML = `
          <div class="rounded-3xl bg-white p-5 shadow-sm space-y-3">
            <div class="flex items-center justify-between">
              <h2 class="font-display text-base font-bold">算力实例 (${state.instances.length})</h2>
              <button type="button" onclick="switchView('hud','compute')" class="text-xs font-bold text-[#1677FF]">完整控制台 →</button>
            </div>
            <div class="space-y-3">
              ${state.instances.map(i => `
                <div class="rounded-2xl bg-[#F6F7F9] p-4 space-y-2.5">
                  <div class="flex items-center justify-between">
                    <div>
                      <div class="font-mono text-sm font-bold text-[#111827]">${escapeHtml(i.name)}</div>
                      <div class="font-mono text-[11px] text-zinc-500">${i.vcpu}核 / ${i.ramGiB}G / ${i.cowGiB}G · ${i.ip}</div>
                    </div>
                    <span class="px-2.5 py-0.5 rounded-full text-[11px] font-bold ${i.status === 'running' ? 'bg-[#DDF6E4] text-emerald-800' : 'bg-zinc-200 text-zinc-600'}">${i.status === 'running' ? '运行' : '停止'}</span>
                  </div>
                  <div class="flex gap-2">
                    <button type="button" onclick="openXtermModal('root@${escapeHtml(i.name)}')" class="flex-1 min-h-[38px] rounded-xl bg-white text-xs font-bold text-[#1677FF] shadow-sm">终端 SSH</button>
                    <button type="button" data-mob-toggle="${i.id}" class="flex-1 min-h-[38px] rounded-xl bg-white text-xs font-bold text-[#111827] shadow-sm">${i.status === 'running' ? '停止' : '启动'}</button>
                  </div>
                </div>
              `).join('')}
            </div>
          </div>
        `;
      } else if (state.mobTab === 'ops') {
        body.innerHTML = `
          <div class="rounded-3xl bg-white p-5 shadow-sm space-y-3">
            <h2 class="font-display text-base font-bold">白话进程字典</h2>
            <div class="space-y-2.5">
              ${state.processes.slice(0, 7).map(p => `
                <div class="rounded-2xl bg-[#F6F7F9] p-3.5 flex items-center justify-between gap-3">
                  <div class="min-w-0">
                    <div class="font-mono text-xs font-bold text-[#111827]">${escapeHtml(p.name)} <span class="text-zinc-400 font-normal">PID ${p.pid}</span></div>
                    <div class="text-xs text-zinc-500 mt-0.5 leading-snug">${escapeHtml(PROCESS_DICTIONARY[p.name] || '系统后台服务')}</div>
                  </div>
                  <button type="button" data-mob-kill="${p.pid}" class="shrink-0 px-3 py-1.5 rounded-xl bg-white text-xs font-bold text-red-600 shadow-sm">结束</button>
                </div>
              `).join('')}
            </div>
          </div>
        `;
      } else {
        body.innerHTML = `
          <div class="rounded-3xl bg-white p-5 shadow-sm space-y-4">
            <h2 class="font-display text-base font-bold">系统与推送设置</h2>
            <div class="space-y-3 text-sm">
              <div class="flex items-center justify-between p-3 rounded-2xl bg-[#F6F7F9]">
                <span>无垣带宽模式</span>
                <button type="button" id="mobModeFlip" class="px-3 py-1 rounded-xl bg-[#1677FF] text-white text-xs font-bold">${state.wuyuanMode === 'direct2053' ? '直连 50M' : 'CF 隧道'}</button>
              </div>
              <div class="flex items-center justify-between p-3 rounded-2xl bg-[#F6F7F9]">
                <span>桌面端控制台主题</span>
                <button type="button" id="mobHudThemeFlip" class="px-3 py-1 rounded-xl bg-white text-xs font-bold text-[#111827] shadow-sm">${state.hudTheme === 'dark' ? '纯黑' : '浅灰'}</button>
              </div>
              <button type="button" onclick="switchView('hud','backup')" class="w-full min-h-[44px] rounded-2xl bg-[#1677FF] text-white font-bold text-sm">管理 S3 / Telegram 备份</button>
            </div>
          </div>
        `;
      }

      body.querySelectorAll('[data-mob-sw]').forEach(btn => btn.addEventListener('click', () => {
        const k = btn.dataset.mobSw;
        state.switches[k] = !state.switches[k];
        if (k === 'direct50m') state.wuyuanMode = state.switches[k] ? 'direct2053' : 'cfTunnel';
        saveState();
        renderMobileConsole();
        showToast('快捷控制已更新', 'ok');
      }));
      body.querySelectorAll('[data-mob-toggle]').forEach(btn => btn.addEventListener('click', async () => {
        const inst = state.instances.find(x => x.id === btn.dataset.mobToggle);
        if (!inst) return;
        const act = inst.status === 'running' ? 'stop' : 'start';
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/${act}`, { method: 'POST' });
        if (res.ok) { await refreshInstances(); renderMobileConsole(); }
      }));
      body.querySelectorAll('[data-mob-kill]').forEach(btn => btn.addEventListener('click', async () => {
        const pid = Number(btn.dataset.mobKill);
        const res = await apiJson(`/api/v1/processes/${pid}`, { method: 'DELETE' });
        if (res.ok) {
          state.processes = state.processes.filter(x => x.pid !== pid);
          renderMobileConsole();
          showToast(`已结束进程 PID ${pid}`, 'warn');
        } else showToast(res.error || '终止失败', 'warn');
      }));
      const mf = document.getElementById('mobModeFlip');
      if (mf) mf.addEventListener('click', async () => {
        const nextMode = state.wuyuanMode === 'direct2053' ? 'cfTunnel' : 'direct2053';
        await apiJson('/api/v1/gateway/mode', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ mode: nextMode })
        });
        state.wuyuanMode = nextMode;
        state.switches.direct50m = state.wuyuanMode === 'direct2053';
        saveState(); renderMobileConsole();
      });
      const hf = document.getElementById('mobHudThemeFlip');
      if (hf) hf.addEventListener('click', () => { toggleHudTheme(); renderMobileConsole(); });
    }

    window.setMobTab = function (tab) {
      state.mobTab = tab;
      saveState();
      renderMobileConsole();
      window.updateLiquidDockLens(false);
    };
    initLiquidDockDrag();
    window.addEventListener('resize', () => {
      if (state.currentView === 'mobile') window.updateLiquidDockLens(true);
    });

    // Boot initial view + live backend sync
    window.switchView(state.currentView);
    hydrateBackendState();
    connectEventStream();
// [unwrapped close] })();
