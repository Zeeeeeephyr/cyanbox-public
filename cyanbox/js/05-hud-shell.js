    /* ---------------------------------------------------------------
       7. VIEW 2: HUD SHELL, THEME, TABS, SIDEBAR, PROBE RINGS & METRICS
       --------------------------------------------------------------- */
    const HUD_MOD_TITLES = {
      overview: '概览', cluster: '集群', compute: '实例', templates: '镜像市场',
      appstore: '应用商店', gitci: '代码与构建', workers: '边缘函数', wuyuan: '内网穿透',
      databases: '数据库', toolbox: '工具箱', backup: '备份与通知'
    };

    function applyHudTheme() {
      const hud = document.getElementById('view-hud');
      const modal = document.getElementById('modalOverlay');
      const isLight = state.hudTheme === 'light';
      hud.classList.toggle('hud-light', isLight);
      if (modal) modal.classList.toggle('hud-light', isLight);
      document.getElementById('hudThemeLabel').textContent = isLight ? '纯黑模式' : '浅灰模式';
      document.getElementById('hudHeaderThemeTxt').textContent = isLight ? '浅灰' : '纯黑';
      document.getElementById('hudThemeIcon').setAttribute('icon', isLight ? 'lucide:moon' : 'lucide:sun');
      if (window.HaloEngine) window.HaloEngine.rebuildTheme();
      renderProbeRings();
    }

    function toggleHudTheme() {
      state.hudTheme = state.hudTheme === 'dark' ? 'light' : 'dark';
      saveState();
      applyHudTheme();
    }
    document.getElementById('hudThemeToggle').addEventListener('click', toggleHudTheme);
    document.getElementById('hudHeaderThemeBtn').addEventListener('click', toggleHudTheme);

    const hudSidebar = document.getElementById('hudSidebar');
    document.getElementById('hudPinSidebarBtn').addEventListener('click', () => {
      hudSidebar.classList.toggle('pinned');
    });

    function renderHudTabs() {
      const bar = document.getElementById('hudTabsBar');
      bar.innerHTML = state.hudTabs.map(mod => {
        const active = mod === state.hudActiveMod;
        return `
          <div class="inline-flex items-center border text-[11px] font-mono shrink-0"
               style="border-color:${active ? 'var(--hud-line-strong)' : 'var(--hud-line)'};background:${active ? 'var(--hud-panel-2)' : 'transparent'};color:${active ? 'var(--hud-white)' : 'var(--hud-dim)'};">
            <button type="button" data-tab-mod="${mod}" class="px-2.5 py-1 whitespace-nowrap hover:opacity-100">${HUD_MOD_TITLES[mod] || mod}</button>
            ${state.hudTabs.length > 1 ? `<button type="button" data-close-tab="${mod}" class="pr-2 pl-0.5 opacity-60 hover:opacity-100">×</button>` : ''}
          </div>
        `;
      }).join('');

      bar.querySelectorAll('[data-tab-mod]').forEach(b => b.addEventListener('click', () => openHudModule(b.dataset.tabMod)));
      bar.querySelectorAll('[data-close-tab]').forEach(b => b.addEventListener('click', e => {
        e.stopPropagation();
        const m = b.dataset.closeTab;
        state.hudTabs = state.hudTabs.filter(x => x !== m);
        if (state.hudActiveMod === m) state.hudActiveMod = state.hudTabs[state.hudTabs.length - 1] || 'overview';
        saveState();
        openHudModule(state.hudActiveMod);
      }));
    }

    function renderHudSecondaryCol(mod) {
      const col = document.getElementById('hudSecondaryCol');
      if (!col) return;
      const flatModules = ['compute', 'toolbox', 'cluster', 'gitci', 'backup'];
      if (!flatModules.includes(mod)) {
        col.classList.add('hidden');
        col.classList.remove('flex');
        col.innerHTML = '';
        return;
      }
      col.classList.remove('hidden');
      col.classList.add('flex');

      const btnStyle = active => `border-left: 2px solid ${active ? 'var(--hud-white)' : 'transparent'}; background: ${active ? 'var(--hud-panel-2)' : 'transparent'}; color: ${active ? 'var(--hud-white)' : 'var(--hud-dim)'};`;

      if (mod === 'compute') {
        if (!state.instances.some(i => i.id === state.selectedInstanceId) && state.instances.length) {
          state.selectedInstanceId = state.instances[0].id;
        }
        window.__batchSelectedInst = window.__batchSelectedInst || [];
        const renderInstItem = inst => {
          const active = state.computeLeftMode === 'instance' && state.selectedInstanceId === inst.id;
          const checked = window.__batchSelectedInst.includes(inst.name);
          const dotCls = inst.status === 'running' ? 'bg-emerald-400' : inst.status === 'paused' ? 'bg-amber-400' : 'bg-zinc-600';
          const kindLabel = inst.kind === 'microvm' ? 'VM' : inst.kind === 'binary' ? '单二进制' : '容器';
          return `
            <div class="w-full px-2 py-1.5 flex items-start gap-1.5 transition-colors" style="${btnStyle(active)}">
              <input type="checkbox" data-batch-chk="${escapeHtml(inst.name)}" ${checked ? 'checked' : ''} class="mt-1 shrink-0" />
              <button type="button" data-col2-inst="${inst.id}" class="flex-1 min-w-0 text-left">
                <div class="flex items-center gap-1.5 truncate font-semibold">
                  <span class="w-1.5 h-1.5 rounded-full shrink-0 ${dotCls}"></span>
                  <span class="truncate">${escapeHtml(inst.name)}</span>
                </div>
                <div class="text-[10px] truncate mt-0.5" style="color: var(--hud-dim);">${safeNum(inst.vcpu,2)}核/${safeNum(inst.ramGiB,2)}G/${safeNum(inst.cowGiB,8)}G · ${kindLabel}</div>
                ${inst.notes ? `<div class="text-[10px] truncate" style="color: var(--hud-teal);">${escapeHtml(inst.notes)}</div>` : ''}
              </button>
              <button type="button" data-rename-inst="${escapeHtml(inst.name)}" title="重命名与备注" class="px-1 opacity-60 hover:opacity-100 text-[11px] shrink-0">✎</button>
            </div>
          `;
        };
        const localInsts = state.instances.filter(i => !i.remote);
        const remoteByNode = new Map();
        (state.clusterNodes || []).forEach(n => {
          if (n.region === 'SuperAdmin' || n.name === 'localhost') return;
          const nid = n.id || n.nodeId || n.name;
          const disp = n.remark ? `${n.name || nid} (${n.remark})` : (n.name || nid);
          remoteByNode.set(nid, { name: disp, items: [] });
        });
        state.instances.filter(i => i.remote).forEach(i => {
          const key = i.nodeId || i.nodeName || 'remote';
          if (!remoteByNode.has(key)) remoteByNode.set(key, { name: i.nodeName || key, items: [] });
          remoteByNode.get(key).items.push(i);
        });
        const pveGroups = Array.isArray(window.__pveClusterGroups) ? window.__pveClusterGroups : [];
        if (!window.__pveClusterLoading) {
          window.__pveClusterLoading = true;
          apiJson('/api/v1/pve/cluster-instances').then(res => {
            window.__pveClusterLoading = false;
            if (res.ok && Array.isArray(res.pveGroups)) {
              const prevJson = JSON.stringify(window.__pveClusterGroups || []);
              const nextJson = JSON.stringify(res.pveGroups);
              window.__pveClusterGroups = res.pveGroups;
              if (prevJson !== nextJson && state.activeModule === 'compute') {
                renderHudSecondaryCol('compute');
              }
            }
          }).catch(() => { window.__pveClusterLoading = false; });
        }
        col.innerHTML = `
          <div class="h-12 px-2.5 flex items-center justify-between gap-1 border-b shrink-0" style="border-color: var(--hud-line);">
            <span class="font-mono text-[11px] font-bold truncate" style="color: var(--hud-white);">实例 (${state.instances.length})</span>
            <div class="flex items-center gap-1 shrink-0">
              <button type="button" id="col2RefreshInstBtn" title="同步 Docker / a3s-box" class="px-1.5 py-1 border text-[10px] font-mono" style="border-color: var(--hud-line-strong); color: var(--hud-teal);">刷新</button>
              <button type="button" id="col2ImportOciBtn" title="导入 OCI .tar.gz" class="px-1.5 py-1 border text-[10px] font-mono" style="border-color: var(--hud-line-strong); color: var(--hud-white);">导入</button>
              <button type="button" id="col2NewInstBtn" class="px-2 py-1 text-[11px] font-mono font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建</button>
            </div>
          </div>
          <div class="px-2 py-1.5 border-b flex flex-wrap items-center gap-1 font-mono text-[10px]" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
            <button type="button" data-batch-act="start" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line);">批量启</button>
            <button type="button" data-batch-act="stop" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line);">批停</button>
            <button type="button" data-batch-act="pause" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line);">批暂停</button>
            <button type="button" data-batch-act="delete" class="px-1.5 py-0.5 border text-rose-400" style="border-color: var(--hud-line);">批删</button>
          </div>
          <div class="flex-1 overflow-y-auto py-1.5 space-y-1 font-mono text-xs">
            <details open class="group">
              <summary class="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider cursor-pointer select-none flex items-center justify-between" style="color: var(--hud-teal); background: var(--hud-panel-2);">
                <span>本机节点 (${localInsts.length})</span>
                <span class="opacity-60">▾</span>
              </summary>
              <div class="space-y-0.5 pt-0.5">
                ${localInsts.length ? localInsts.map(renderInstItem).join('') : '<div class="px-3 py-1.5 text-[10px]" style="color: var(--hud-dim);">暂无本机实例</div>'}
              </div>
            </details>
            ${Array.from(remoteByNode.entries()).map(([nid, grp]) => `
              <details open class="group">
                <summary class="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider cursor-pointer select-none flex items-center justify-between" style="color: #38bdf8; background: var(--hud-panel-2);">
                  <span class="truncate">远端节点: ${escapeHtml(grp.name)} (${grp.items.length})</span>
                  <span class="opacity-60">▾</span>
                </summary>
                <div class="space-y-0.5 pt-0.5">${grp.items.map(renderInstItem).join('')}</div>
              </details>
            `).join('')}
            ${pveGroups.map(pg => `
              <details open class="group">
                <summary class="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider cursor-pointer select-none flex items-center justify-between" style="color: #f59e0b; background: var(--hud-panel-2);">
                  <span class="truncate">PVE 节点: ${escapeHtml(pg.pveName)} (${(pg.instances || []).length})</span>
                  <span class="opacity-60">▾</span>
                </summary>
                <div class="space-y-0.5 pt-0.5">
                  ${pg.error ? `<div class="px-2.5 py-1.5 text-[10px] text-rose-400 border-b" style="border-color: var(--hud-line);">${escapeHtml(pg.error)}</div>` : ''}
                  ${(pg.instances || []).map(vm => {
                    const up = vm.status === 'running';
                    const dot = up ? 'bg-emerald-400' : 'bg-zinc-600';
                    return `
                      <div class="px-2.5 py-1.5 border-b space-y-1" style="border-color: var(--hud-line);">
                        <div class="flex items-center justify-between gap-1">
                          <div class="flex items-center gap-1.5 min-w-0">
                            <span class="w-1.5 h-1.5 rounded-full shrink-0 ${dot}"></span>
                            <span class="truncate font-semibold">${escapeHtml(vm.name || ('VM-' + vm.vmid))}</span>
                          </div>
                          <span class="text-[9px] px-1 border" style="border-color: var(--hud-line); color: var(--hud-dim);">${escapeHtml(String(vm.kind || 'qemu').toUpperCase())} #${vm.vmid}</span>
                        </div>
                        <div class="text-[10px] truncate" style="color: var(--hud-dim);">${safeNum(vm.vcpu, 1)}核/${safeNum(vm.ramGiB, 1)}G/${safeNum(vm.diskGiB, 0)}G · ${escapeHtml(vm.ip || '无IP')}</div>
                        <div class="flex flex-wrap gap-1 text-[9px]">
                          <button type="button" data-pve-act="${up ? 'stop' : 'start'}" data-pve-id="${escapeHtml(vm.pveId)}" data-pve-kind="${escapeHtml(vm.kind)}" data-pve-vmid="${vm.vmid}" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line-strong);">${up ? '停止' : '启动'}</button>
                          <button type="button" data-pve-act="snapshot" data-pve-id="${escapeHtml(vm.pveId)}" data-pve-kind="${escapeHtml(vm.kind)}" data-pve-vmid="${vm.vmid}" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line);">快照</button>
                          <a href="${escapeHtml(vm.consoleUrl || '#')}" target="_blank" rel="noopener" class="px-1.5 py-0.5 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">VNC</a>
                          <a href="${escapeHtml(vm.termUrl || '#')}" target="_blank" rel="noopener" class="px-1.5 py-0.5 border" style="border-color: var(--hud-line);">终端</a>
                          <button type="button" data-pve-install="${escapeHtml(vm.pveId)}" data-pve-node="${escapeHtml(vm.pveNode || '')}" data-pve-vmid="${vm.vmid}" class="px-1.5 py-0.5 border text-amber-400" style="border-color: var(--hud-line);">安装 CyanBox 节点</button>
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              </details>
            `).join('')}
            <div class="my-2 border-t" style="border-color: var(--hud-line);"></div>
            ${[].map(([m, label, icon]) => {
              const active = state.computeLeftMode === m;
              return `
                <button type="button" data-col2-cmode="${m}" class="w-full px-3 py-2 text-left flex items-center gap-2 transition-colors" style="${btnStyle(active)}">
                  <iconify-icon icon="${icon}" class="text-sm shrink-0"></iconify-icon>
                  <span class="truncate">${label}</span>
                </button>
              `;
            }).join('')}
          </div>
        `;
        col.querySelectorAll('[data-batch-chk]').forEach(chk => chk.addEventListener('change', () => {
          const n = chk.dataset.batchChk;
          if (chk.checked) {
            if (!window.__batchSelectedInst.includes(n)) window.__batchSelectedInst.push(n);
          } else {
            window.__batchSelectedInst = window.__batchSelectedInst.filter(x => x !== n);
          }
        }));
        col.querySelectorAll('[data-batch-act]').forEach(b => b.addEventListener('click', async () => {
          const names = window.__batchSelectedInst || [];
          if (!names.length) { showToast('请先勾选左侧实例复选框', 'warn'); return; }
          const res = await window.runAsyncTask({
            title: `批量${b.textContent} (${names.length} 个实例)`,
            url: '/api/v1/instances/batch',
            method: 'POST',
            body: { names, action: b.dataset.batchAct }
          });
          if (res.ok) {
            window.__batchSelectedInst = [];
            await refreshInstances();
            renderHudSecondaryCol('compute');
            renderComputeModule();
          }
        }));
        col.querySelectorAll('[data-rename-inst]').forEach(b => b.addEventListener('click', e => {
          e.stopPropagation();
          const inst = state.instances.find(x => x.name === b.dataset.renameInst);
          if (inst && window.openRenameNotesModal) window.openRenameNotesModal(inst);
        }));
        document.getElementById('col2RefreshInstBtn')?.addEventListener('click', async () => {
          window.__pveClusterGroups = null;
          await refreshInstances(true);
          renderHudSecondaryCol('compute');
          showToast('已同步 Docker、a3s-box 与 PVE 实例状态', 'ok');
        });
        col.querySelectorAll('[data-pve-act]').forEach(b => b.addEventListener('click', async () => {
          const res = await apiJson(`/api/v1/pve/${encodeURIComponent(b.dataset.pveId)}/action`, {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ kind: b.dataset.pveKind, vmid: Number(b.dataset.pveVmid), action: b.dataset.pveAct })
          });
          showToast(res.ok ? `PVE #${b.dataset.pveVmid} ${b.dataset.pveAct} 已提交` : (res.error || 'PVE 操作失败'), res.ok ? 'ok' : 'warn');
          window.__pveClusterGroups = null;
          setTimeout(() => renderHudSecondaryCol('compute'), 1200);
        }));
        col.querySelectorAll('[data-pve-install]').forEach(b => b.addEventListener('click', async () => {
          const res = await apiJson(`/api/v1/pve/${encodeURIComponent(b.dataset.pveInstall)}/install-node`, {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ pveNode: b.dataset.pveNode, vmid: Number(b.dataset.pveVmid), hubUrl: location.origin })
          });
          showToast(res.ok ? `已通过 QEMU Guest Agent 向 VM #${b.dataset.pveVmid} 下发 CyanBox 节点安装` : (res.error || '安装下发失败'), res.ok ? 'ok' : 'warn');
        }));
        document.getElementById('col2ImportOciBtn')?.addEventListener('click', () => {
          if (window.openImportOciModal) window.openImportOciModal();
        });
        col.querySelectorAll('[data-col2-inst]').forEach(b => b.addEventListener('click', () => {
          disposeActiveInstanceSessions();
          state.computeLeftMode = 'instance';
          state.selectedInstanceId = b.dataset.col2Inst;
          saveState();
          renderHudSecondaryCol('compute');
          renderComputeModule();
        }));
        col.querySelectorAll('[data-col2-cmode]').forEach(b => b.addEventListener('click', async () => {
          disposeActiveInstanceSessions();
          state.computeLeftMode = b.dataset.col2Cmode;
          if (state.computeLeftMode === 'volumes') {
            const result = await apiJson('/api/v1/volumes');
            if (result.ok) state.ociVolumes = result.volumes;
            else showToast(result.error || '读取存储卷失败', 'warn');
          } else if (state.computeLeftMode === 'networks') {
            const result = await apiJson('/api/v1/networks');
            if (result.ok) state.dockerNetworks = result.networks || [];
            else showToast(result.error || '读取网络列表失败', 'warn');
          }
          saveState();
          renderHudSecondaryCol('compute');
          renderComputeModule();
        }));
        const addQuick = document.getElementById('col2NewInstBtn');
        if (addQuick) addQuick.addEventListener('click', () => {
          const tplOpts = (state.templatesList.length ? state.templatesList : [{ id: 'dwm', family: 'desktop', image: 'cyanbox/desktop-dwm:13' }, { id: 'xfce', family: 'desktop', image: 'cyanbox/desktop-xfce:13' }, { id: 'node', family: 'server', image: 'cyanbox/node:13' }])
            .map(t => `<option value="${escapeHtml(t.id)}">${escapeHtml(t.id)} · ${escapeHtml(t.family)} (${escapeHtml(t.image)})</option>`).join('');
          const cyanNodes = (state.clusterNodes || []).filter(n => !String(n.endpointUrl || '').endsWith(':8120'));
          const nodeOpts = `<option value="">本机主控节点</option>` + cyanNodes.map(n => {
            const nid = n.id || n.nodeId || '';
            return nid ? `<option value="${escapeHtml(nid)}">${escapeHtml(n.name || nid)} (${escapeHtml(nid)})</option>` : '';
          }).join('');
          openModal('新建算力实例', `
            <form id="newInstModalForm" class="space-y-3 font-mono text-xs">
              <div><label class="block text-zinc-400 mb-1">实例名称</label><input id="newInstName" required value="cb-${Math.floor(Math.random()*900+100)}" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white" /></div>
              <div><label class="block text-zinc-400 mb-1">目标节点</label><select id="newInstNode" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white">${nodeOpts}</select></div>
              <div><label class="block text-zinc-400 mb-1">隔离盒模板 (14 项精简配方)</label><select id="newInstTpl" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white">${tplOpts}</select></div>
              <div id="newInstKioskBox" class="hidden"><label class="block text-amber-400 mb-1">目标网址 / 域名 (Target URL, Kiosk 必填)</label><input id="newInstTargetUrl" type="url" placeholder="https://example.com" class="w-full px-3 py-2 border border-amber-500/60 bg-black text-white" /></div>
              <div><label class="block text-zinc-400 mb-1">运行模式</label><select id="newInstKind" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white"><option value="container">Kiri / Docker 容器</option><option value="microvm">MicroVM (KVM / WHPX)</option></select></div>
              <div class="flex justify-end gap-2 pt-2"><button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border border-zinc-700 text-zinc-300">取消</button><button type="submit" class="px-4 py-1.5 bg-white text-black font-bold">立即创建并探测端口</button></div>
            </form>
          `);
          const toggleKiosk = () => {
            const isKiosk = document.getElementById('newInstTpl')?.value === 'kiosk';
            document.getElementById('newInstKioskBox')?.classList.toggle('hidden', !isKiosk);
            const inp = document.getElementById('newInstTargetUrl');
            if (inp) inp.required = isKiosk;
          };
          toggleKiosk();
          document.getElementById('newInstTpl')?.addEventListener('change', toggleKiosk);
          document.getElementById('newInstModalForm').addEventListener('submit', async e => {
            e.preventDefault();
            const instName = document.getElementById('newInstName').value.trim();
            const targetNode = document.getElementById('newInstNode').value;
            const tplId = document.getElementById('newInstTpl').value;
            const targetUrl = document.getElementById('newInstTargetUrl')?.value.trim() || '';
            if (tplId === 'kiosk' && !targetUrl) { showToast('kiosk 模板必须填写目标网址 / 域名', 'warn'); return; }
            const instKind = document.getElementById('newInstKind').value;
            document.getElementById('modalCloseBtn').click();
            const res = await window.runAsyncTask({
              title: `创建实例 · ${instName}`,
              url: '/api/v1/instances',
              method: 'POST',
              body: {
                name: instName,
                templateId: tplId,
                targetUrl: targetUrl || undefined,
                kind: instKind,
                nodeId: targetNode || undefined
              },
              onDone: async (doneRes) => {
                await refreshInstances(true);
                const created = doneRes?.instance || doneRes?.result?.instance || (state.instances || []).find(i => i.name === instName);
                if (created) {
                  state.computeLeftMode = 'instance';
                  state.selectedInstanceId = created.id;
                  state.instanceTab = 'ports';
                  saveState();
                }
                renderHudSecondaryCol('compute');
                renderComputeModule();
              }
            });
            if (!res.ok) showToast(res.error || '创建实例失败', 'warn');
          });
        });
      } else {
        const MENU_MAP = {
          toolbox: {
            title: '工具箱',
            key: 'toolboxSubTab',
            items: [
              ['files', '文件管理', 'lucide:folder-open'],
              ['terminal', '远程终端', 'lucide:terminal'],
              ['processes', '进程管理', 'lucide:activity'],
              ['clamav', '病毒查杀', 'lucide:shield-alert']
            ],
            render: renderToolboxModule
          },
          cluster: {
            title: '集群与节点',
            key: 'clusterSubTab',
            items: [
              ['nodes', '节点状态', 'lucide:server'],
              ['alerts', '告警阈值', 'lucide:bell-ring']
            ],
            render: renderClusterModule
          },
          gitci: {
            title: '代码与构建',
            key: 'gitciSubTab',
            items: [
              ['stacks', '编排中心', 'lucide:layers'],
              ['railpack', 'Git 源码一键部署', 'lucide:rocket'],
              ['repos', '私有仓库 & SSH 密钥', 'lucide:git-branch'],
              ['runtimes', '运行环境', 'lucide:code-2'],
              ['images', 'OCI 镜像', 'lucide:disc'],
              ['volumes', '存储卷', 'lucide:hard-drive'],
              ['networks', '网络管理', 'lucide:network']
            ],
            render: renderGitCiModule
          },
          backup: {
            title: '备份与通知',
            key: 'backupSubTab',
            items: [
              ['export', '快照与导出', 'lucide:archive'],
              ['channels', '通知渠道', 'lucide:send'],
              ['logs', '实时事件日志', 'lucide:scroll-text']
            ],
            render: renderBackupModule
          }
        };
        const cfg = MENU_MAP[mod];
        col.innerHTML = `
          <div class="h-12 px-3 flex items-center border-b shrink-0" style="border-color: var(--hud-line);">
            <span class="font-mono text-xs font-bold" style="color: var(--hud-white);">${cfg.title}</span>
          </div>
          <div class="flex-1 overflow-y-auto py-1.5 space-y-0.5 font-mono text-xs">
            ${cfg.items.map(([id, label, icon]) => {
              const active = state[cfg.key] === id;
              return `
                <button type="button" data-col2-sub="${id}" class="w-full px-3 py-2.5 text-left flex items-center gap-2 transition-colors" style="${btnStyle(active)}">
                  <iconify-icon icon="${icon}" class="text-sm shrink-0"></iconify-icon>
                  <span class="truncate">${label}</span>
                </button>
              `;
            }).join('')}
          </div>
        `;
        col.querySelectorAll('[data-col2-sub]').forEach(b => b.addEventListener('click', () => {
          state[cfg.key] = b.dataset.col2Sub;
          saveState();
          renderHudSecondaryCol(mod);
          cfg.render();
        }));
      }
    }

    function openHudModule(mod) {
      if (mod !== 'compute') disposeActiveInstanceSessions();
      state.hudActiveMod = mod;
      if (!state.hudTabs.includes(mod)) state.hudTabs.push(mod);
      saveState();
      renderHudTabs();
      renderHudSecondaryCol(mod);

      document.querySelectorAll('#hudAccordionNav button[data-mod]').forEach(b => {
        const active = b.dataset.mod === mod;
        b.classList.toggle('active', active);
        b.style.color = active ? 'var(--hud-white)' : 'var(--hud-dim)';
      });

      document.querySelectorAll('.hud-module').forEach(sec => {
        sec.classList.toggle('hidden', sec.id !== 'hud-mod-' + mod);
      });

      const renderers = {
        overview: renderProbeRings,
        cluster: renderClusterModule,
        compute: renderComputeModule,
        templates: renderTemplatesModule,
        appstore: renderAppStoreModule,
        gitci: renderGitCiModule,
        workers: renderWorkersModule,
        wuyuan: renderWuyuanModule,
        databases: renderDatabasesModule,
        toolbox: renderToolboxModule,
        backup: renderBackupModule
      };
      if (renderers[mod]) renderers[mod]();
      if (mod === 'overview' && window.HaloEngine) {
        setTimeout(() => { window.HaloEngine.resize(); window.HaloEngine.refreshMeta(); }, 30);
      }
    }

    document.querySelectorAll('#hudAccordionNav button[data-mod]').forEach(b => {
      b.addEventListener('click', () => openHudModule(b.dataset.mod));
    });

    function renderProbeRings() {
      const grid = document.getElementById('hudRingsGrid');
      if (!grid) return;
      const m = state.metrics;
      const memPct = Math.round((m.memUsed / m.memTotal) * 100);
      const loadPct = Math.min(100, Math.round((m.load1 / 4) * 100));
      const items = [
        { k: 'CPU 算力', val: m.cpu.toFixed(1) + '%', pct: m.cpu, sub: '8核 · 隔离引擎', col: 'var(--hud-white)' },
        { k: '内存分配', val: memPct + '%', pct: memPct, sub: `${m.memUsed.toFixed(1)}/${m.memTotal}G`, col: 'var(--hud-pink)' },
        { k: '系统负载', val: m.load1.toFixed(2), pct: loadPct, sub: `${m.load1.toFixed(2)} / ${m.load5.toFixed(2)} / ${m.load15.toFixed(2)}`, col: 'var(--hud-teal)' },
        { k: '磁盘空间', val: m.diskPct.toFixed(1) + '%', pct: m.diskPct, sub: `读 ${m.diskRead} / 写 ${m.diskWrite} MB/s`, col: 'var(--hud-white)' },
        { k: m.gpuAvailable ? (m.gpuName || 'GPU') : 'GPU', val: m.gpuAvailable ? (safeFixed(m.gpuUtil, 0) + '%') : '无 GPU', pct: m.gpuAvailable ? safeNum(m.gpuUtil, 0) : 0, sub: m.gpuAvailable ? `显存 ${safeFixed(m.gpuVramUsed, 1)}/${safeFixed(m.gpuVramTotal, 1)}G` : '未检测到独立显卡', col: 'var(--hud-teal)' }
      ];
      const r = 24, circ = 2 * Math.PI * r;
      grid.innerHTML = items.map(it => {
        const off = circ * (1 - Math.max(0, Math.min(100, it.pct)) / 100);
        return `
          <div class="p-3 border flex items-center gap-3 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <svg width="60" height="60" viewBox="0 0 60 60" class="shrink-0 -rotate-90">
              <circle cx="30" cy="30" r="${r}" fill="none" stroke="var(--hud-line-strong)" stroke-width="4" />
              <circle cx="30" cy="30" r="${r}" fill="none" stroke="${it.col}" stroke-width="4" stroke-dasharray="${circ.toFixed(1)}" stroke-dashoffset="${off.toFixed(1)}" />
            </svg>
            <div class="min-w-0">
              <div class="font-mono text-[10px]" style="color: var(--hud-dim);">${it.k}</div>
              <div class="font-mono text-base font-extrabold tabular-nums" style="color: var(--hud-white);">${it.val}</div>
              <div class="font-mono text-[10px] truncate tabular-nums" style="color: var(--hud-dim);">${it.sub}</div>
            </div>
          </div>
        `;
      }).join('');
    }

    async function refreshSystemMetrics() {
      if (state.auth && !state.auth.authenticated) return;
      try {
        const d = await apiJson('/api/v1/system');
        if (!d.ok) return;
        const m = state.metrics;
        m.cpu = safeNum(d.cpuPct, m.cpu);
        m.memUsed = safeNum(d.memUsedGiB, m.memUsed);
        m.memTotal = safeNum(d.memTotalGiB, m.memTotal) || 1;
        m.diskPct = safeNum(d.diskPct, m.diskPct);
        m.diskUsedGiB = safeNum(d.diskUsedGiB, 0);
        m.diskTotalGiB = safeNum(d.diskTotalGiB, 0);
        m.load1 = safeNum(d.load1, m.load1);
        m.load5 = safeNum(d.load5, m.load5);
        m.load15 = safeNum(d.load15, m.load15);
        m.gpuAvailable = Boolean(d.gpu?.available);
        m.gpuName = d.gpu?.name || '无 GPU';
        m.gpuUtil = safeNum(d.gpu?.utilPct, 0);
        m.gpuVramUsed = safeNum(d.gpu?.memUsedMb, 0) / 1024.0;
        m.gpuVramTotal = safeNum(d.gpu?.memTotalMb, 0) / 1024.0;
        m.netRxMBs = safeNum(d.io?.netRxMBs, 0);
        m.netTxMBs = safeNum(d.io?.netTxMBs, 0);
        m.netRxMbps = safeNum(d.io?.netRxMbps, 0);
        m.netTxMbps = safeNum(d.io?.netTxMbps, 0);
        m.netIface = d.io?.iface || 'eth0';
        m.diskRead = safeNum(d.io?.diskReadMBs, 0);
        m.diskWrite = safeNum(d.io?.diskWriteMBs, 0);
        m.activeWrites = Array.isArray(d.io?.activeWrites) ? d.io.activeWrites : [];
        m.listeningPorts = Array.isArray(d.io?.listeningPorts) ? d.io.listeningPorts : [];
        m.diskMounts = Array.isArray(d.diskMounts) ? d.diskMounts : [];
        m.powerWatts = safeNum(d.powerWatts, 0);
        if (d.wuyuan?.mode) {
          state.wuyuanMode = d.wuyuan.mode;
          state.switches.direct50m = state.wuyuanMode === 'direct2053';
          m.netThroughput = safeNum(m.netRxMbps + m.netTxMbps, 0);
        }
        if (d.roleZh && !window.__hudRoleManualOverride) {
          state.hudRole = d.roleZh;
          const rBtn = document.getElementById('hudRoleToggleBtn');
          if (rBtn) rBtn.textContent = d.roleZh;
        }
        if (state.currentView === 'hud' && state.hudActiveMod === 'overview') {
          const memPct = (m.memUsed / m.memTotal) * 100;
          document.getElementById('hkpi-cpu').textContent = safeFixed(m.cpu, 1) + '%';
          document.getElementById('hseg-cpu').style.width = safeFixed(m.cpu, 0) + '%';
          document.getElementById('hkpi-mem').textContent = `${safeFixed(m.memUsed, 1)}/${safeFixed(m.memTotal, 1)}G`;
          document.getElementById('hseg-mem').style.width = Math.min(100, safeNum(memPct, 0)).toFixed(0) + '%';
          document.getElementById('hkpi-load').textContent = safeFixed(m.load1, 2);
          document.getElementById('hkpi-disk').textContent = `${safeFixed(m.diskPct, 1)}% (${safeFixed(m.diskUsedGiB, 0)}/${safeFixed(m.diskTotalGiB, 0)}G)`;
          document.getElementById('hseg-disk').style.width = Math.min(100, safeNum(m.diskPct, 0)).toFixed(0) + '%';
          document.getElementById('hkpi-gpu').textContent = m.gpuAvailable ? `${m.gpuName} (${safeFixed(m.gpuUtil, 0)}%)` : '无 GPU';
          document.getElementById('hseg-gpu').style.width = m.gpuAvailable ? `${Math.min(100, safeNum(m.gpuUtil, 0)).toFixed(0)}%` : '0%';
          const totalMbps = safeNum(m.netRxMbps, 0) + safeNum(m.netTxMbps, 0);
          document.getElementById('hkpi-net').textContent = `${totalMbps.toFixed(2)} Mbps (↓${safeFixed(m.netRxMBs, 2)} ↑${safeFixed(m.netTxMBs, 2)} MB/s)`;
          document.getElementById('hseg-net').style.width = `${Math.min(100, Math.max(4, totalMbps)).toFixed(0)}%`;
          if (window.HaloEngine?.refreshMeta) window.HaloEngine.refreshMeta();
          const vms = d.counts?.microvms ?? state.instances.filter(x => x.kind === 'microvm' && x.status === 'running').length;
          const kiris = d.counts?.kiris ?? state.instances.filter(x => x.kind !== 'microvm' && x.status === 'running').length;
          document.getElementById('hkpi-compute').textContent = `${vms} VM / ${kiris} Kiri`;
          renderProbeRings();
        }
      } catch (e) {}
    }

    async function refreshInstances(sync = false) {
      const d = await apiJson(sync ? '/api/v1/instances?sync=1' : '/api/v1/instances');
      if (d.ok && Array.isArray(d.instances)) {
        state.instances = d.instances.map(it => ({ ...it, snapshots: it.snapshots || [] }));
        if (state.currentView === 'hud' && state.hudActiveMod === 'compute') {
          renderHudSecondaryCol('compute');
          renderComputeModule();
        }
      }
    }

    async function hydrateBackendState() {
      await checkAuthSession();
      await Promise.allSettled([
        refreshSystemMetrics(),
        refreshInstances(),
        apiJson('/api/v1/cluster/nodes').then(d => {
          if (d.ok && Array.isArray(d.nodes)) {
            state.clusterNodes = d.nodes.map(n => {
              const rx = safeNum(n.meta?.netRxMbps, 0);
              const tx = safeNum(n.meta?.netTxMbps, 0);
              const bwStr = (rx > 0 || tx > 0) ? `${(rx + tx).toFixed(2)} Mbps` : '0.00 Mbps';
              return {
                id: n.nodeId, name: n.name, remark: n.remark || '', region: n.role || 'Periphery',
                endpointUrl: n.endpointUrl || '',
                key: n.pubkey || 'ed25519',
                cpu: safeFixed(n.meta?.cpuPct ?? 0, 1),
                mem: safeFixed(n.meta?.memPct ?? 0, 1),
                disk: safeFixed(n.meta?.diskPct ?? 0, 1),
                powerWatts: safeNum(n.meta?.powerWatts, 0),
                status: n.status || 'online', bw: bwStr
              };
            });
          }
        }),
        apiJson('/api/v1/gateway/rules').then(d => {
          if (d.ok && Array.isArray(d.rules)) state.wuyuanRules = d.rules;
          if (Array.isArray(d.pendingDomains)) state.pendingDomains = d.pendingDomains;
          if (d.mode) state.wuyuanMode = d.mode;
        }),
        apiJson('/api/v1/templates').then(d => {
          if (d.ok && Array.isArray(d.templates)) state.templatesList = d.templates;
        }),
        apiJson('/api/v1/hub').then(d => {
          if (d.ok && Array.isArray(d.items)) state.communityOci = d.items;
        }),
        apiJson('/api/v1/appstore?limit=60').then(d => {
          if (d.ok && Array.isArray(d.items)) { state.appStoreItems = d.items; state.appStoreTotal = d.total || d.items.length; }
        }),
        apiJson('/api/v1/images').then(d => {
          if (d.ok && Array.isArray(d.images)) {
            state.ociImages = d.images.map(im => {
              const [repo, tag] = String(im.ref || '<none>:latest').split(':');
              return { repo, tag: tag || 'latest', size: (im.sizeMb || 0) + 'M', source: 'Docker' };
            });
          }
        }),
        apiJson('/api/v1/git/repos').then(d => { if (d.ok && Array.isArray(d.repos)) state.gitRepos = d.repos; }),
        apiJson('/api/v1/workers').then(d => { if (d.ok && Array.isArray(d.workers)) state.workers = d.workers; }),
        apiJson('/api/v1/databases').then(d => {
          if (d.ok && Array.isArray(d.databases)) {
            state.databases = d.databases.map(db => ({
              id: db.id, engine: db.engine, host: `${db.host}:${db.port}`, db: db.name,
              user: db.username || db.user, pass: db.pass || db.password || '', note: db.status, created: '-', tool: db.tool || 'WhoDB'
            }));
          }
        }),
        apiJson('/api/v1/processes').then(d => { if (d.ok && Array.isArray(d.processes)) state.processes = d.processes; }),
        apiJson('/api/v1/security/clamav').then(d => { if (d.output) clamScanResult = d.output; }),
        apiJson('/api/v1/backups').then(d => {
          if (d.ok && Array.isArray(d.backups)) {
            state.backups = d.backups.map(b => ({ id: b.id, target: b.target, scope: b.detail || b.kind, size: Math.round((b.sizeBytes || 0) / 1024) + ' KB', time: b.createdAt }));
          }
        }),
        apiJson('/api/v1/notifications').then(d => {
          if (d.ok && d.notifications) {
            if (d.notifications.ntfy_url) state.notifications.ntfyServer = d.notifications.ntfy_url;
            if (d.notifications.ntfy_topic) state.notifications.ntfyTopic = d.notifications.ntfy_topic;
          }
        }),
      ]);
      if (state.currentView === 'hud') {
        renderHudSecondaryCol(state.hudActiveMod);
        const map = { cluster: renderClusterModule, compute: renderComputeModule, templates: renderTemplatesModule, appstore: renderAppStoreModule, gitci: renderGitCiModule, workers: renderWorkersModule, wuyuan: renderWuyuanModule, databases: renderDatabasesModule, toolbox: renderToolboxModule, backup: renderBackupModule };
        if (map[state.hudActiveMod]) map[state.hudActiveMod]();
      } else if (state.currentView === 'mobile') {
        renderMobileConsole();
      }
    }

    let sseReconnectMs = 1500;
    var activeEventSource = null;
    function connectEventStream() {
      if (state.auth && !state.auth.authenticated) return;
      if (activeEventSource) { try { activeEventSource.close(); } catch (e) {} }
      try {
        const es = new EventSource('/api/v1/events/stream');
        activeEventSource = es;
        es.onopen = () => { sseReconnectMs = 1500; };
        es.onerror = () => {
          try { es.close(); } catch (e) {}
          activeEventSource = null;
          setTimeout(connectEventStream, sseReconnectMs);
          sseReconnectMs = Math.min(30000, Math.round(sseReconnectMs * 1.7));
        };
        es.addEventListener('cyanbox', ev => {
          try {
            const data = JSON.parse(ev.data);
            const ts = window.formatUtc8(data.createdAt || data.created_at, true);
            state.eventLog.unshift({ ts, level: data.category || data.level || '事件', msg: data.message });
            const activeTasks = (window.__cyanboxAsyncTasks || []).filter(t => !t.done);
            if (activeTasks.length && data.message) {
              const latest = activeTasks[activeTasks.length - 1];
              window.showAsyncProgress(latest.title, latest.pct, `[${data.category || 'SYS'}] ${data.message}`, false, latest.id);
            }
            if (data.category === 'CI/CD') {
              const log = document.getElementById('actOutputLog');
              if (log) { log.textContent += `\n${data.message}`; log.scrollTop = log.scrollHeight; }
            }
            if (state.eventLog.length > 40) state.eventLog.length = 40;
            if ('Notification' in window && Notification.permission === 'granted') {
              try { new Notification('锡安匣 · ' + (data.category || '事件'), { body: data.message }); } catch (e) {}
            }
            if (state.currentView === 'hud' && state.hudActiveMod === 'backup') renderBackupModule();
          } catch (e) {}
        });
      } catch (e) {}
    }

    setInterval(() => {
      if (state.currentView === 'hud' || state.currentView === 'mobile') refreshSystemMetrics();
    }, 5000);

