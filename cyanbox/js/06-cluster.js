    /* ---------------------------------------------------------------
       8. VIEW 2: MODULES 1-6 (CLUSTER, COMPUTE, MARKET, STORE, GIT, EDGE)
       --------------------------------------------------------------- */
    function renderClusterModule() {
      const root = document.getElementById('hud-mod-cluster');
      const isSuper = state.hudRole === '超级管理员';
      const sub = (state.clusterSubTab === 'rbac' || !state.clusterSubTab) ? 'nodes' : state.clusterSubTab;
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">集群与节点 · ${{ nodes: '节点状态', alerts: '告警阈值' }[sub] || '节点状态'}</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">CyanBox 多节点集群 · Ed25519 密钥认证与 WebSocket 透传 · 当前视角: ${state.hudRole}</p>
          </div>
          <div class="flex items-center gap-2">
            <button type="button" id="refreshClusterBtn" class="min-h-[34px] px-3 py-1.5 border text-xs font-mono" style="border-color: var(--hud-teal); color: var(--hud-teal);">刷新</button>
            ${isSuper && sub === 'nodes' ? `<button type="button" id="addNodeBtn" class="min-h-[34px] px-3 py-1.5 border text-xs font-mono" style="background: var(--hud-white); color: var(--hud-bg); border-color: var(--hud-white);">+ 接入新节点</button>` : ''}
          </div>
        </div>

        ${sub === 'nodes' ? `
          <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
            ${state.clusterNodes.map(n => `
              <div class="p-4 border space-y-3 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div class="flex items-center justify-between">
                  <div>
                    <div class="font-mono text-sm font-bold flex items-center gap-1.5" style="color: var(--hud-white);">
                      <span>${escapeHtml(n.name)}</span>
                      ${n.remark ? `<span class="px-1.5 py-0.5 text-[10px] border border-sky-500/40 text-sky-300 font-normal">${escapeHtml(n.remark)}</span>` : ''}
                      <button type="button" data-edit-remark="${escapeHtml(n.id || n.nodeId || '')}" data-cur-remark="${escapeHtml(n.remark || '')}" title="编辑备注" class="text-[11px] opacity-60 hover:opacity-100">✎</button>
                    </div>
                    <div class="font-mono text-[11px]" style="color: var(--hud-dim);">${escapeHtml(n.region)} · ${escapeHtml(n.bw)}</div>
                  </div>
                  <span class="px-2 py-0.5 font-mono text-[10px] border border-emerald-500/60 text-emerald-400">${escapeHtml(n.status)}</span>
                </div>
                <div class="space-y-2 font-mono text-[11px] tabular-nums">
                  <div><div class="flex justify-between mb-1"><span>CPU</span><span>${n.cpu}%</span></div><div class="h-1.5 bg-zinc-800"><div class="h-full bg-sky-400" style="width:${n.cpu}%"></div></div></div>
                  <div><div class="flex justify-between mb-1"><span>内存</span><span>${n.mem}%</span></div><div class="h-1.5 bg-zinc-800"><div class="h-full bg-pink-400" style="width:${n.mem}%"></div></div></div>
                  <div><div class="flex justify-between mb-1"><span>磁盘存储</span><span>${n.disk}%</span></div><div class="h-1.5 bg-zinc-800"><div class="h-full bg-emerald-400" style="width:${n.disk}%"></div></div></div>
                </div>
                <div class="p-2 border font-mono text-[10px] flex items-center justify-between gap-2" style="background: var(--hud-panel-2); border-color: var(--hud-line);">
                  <span class="truncate" style="color: var(--hud-dim);">${escapeHtml(n.key || n.pubkey || '')}</span>
                  <button type="button" onclick="copyText('${escapeHtml(n.key || n.pubkey || '')}', 'Ed25519 公钥')" class="shrink-0 underline">复制</button>
                </div>
                <div class="font-mono text-[10px]" style="color: var(--hud-dim);">估算功耗: <span style="color: var(--hud-teal);">${n.powerWatts ? `${n.powerWatts}W` : '实时采样中'}</span></div>
                <div class="flex items-center justify-between gap-2 pt-1 font-mono text-[11px]">
                  <button type="button" data-node-ssh="${escapeHtml(n.id || n.nodeId || n.name)}" data-node-name="${escapeHtml(n.name)}" class="px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">Web SSH</button>
                  <button type="button" data-node-files="${escapeHtml(n.id || n.nodeId || '')}" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">节点文件</button>
                  ${n.name !== 'localhost' && n.region !== 'SuperAdmin' ? `<button type="button" data-del-node="${escapeHtml(n.id || n.nodeId || '')}" class="px-2.5 py-1 border border-rose-500/60 text-rose-400">删除</button>` : ''}
                </div>
              </div>
            `).join('')}
          </div>
          <div class="grid grid-cols-1 lg:grid-cols-3 gap-4 mt-4 font-mono text-xs">
            <div class="p-4 border space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="font-bold" style="color: var(--hud-white);">⚡ 实时功耗与月度电费估算</div>
              <div id="powerCostSummary" style="color: var(--hud-teal);">读取 nvidia-smi 与宿主功耗...</div>
            </div>
            <div class="p-4 border space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="font-bold" style="color: var(--hud-white);">Wake-on-LAN (WOL 远程唤醒)</div>
              <div class="flex gap-2">
                <input id="wolMacInp" placeholder="AA:BB:CC:DD:EE:FF" class="flex-1 px-2 py-1 border bg-transparent" style="border-color: var(--hud-line);" />
                <button type="button" id="wolSendBtn" class="px-3 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">发送唤醒包</button>
              </div>
            </div>
            <div class="p-4 border space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex items-center justify-between">
                <span class="font-bold" style="color: var(--hud-white);">PVE 轻量接入 (PVEAPIToken)</span>
                <button type="button" id="addPveNodeBtn" class="px-2 py-0.5 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">+ 接入 PVE</button>
              </div>
              <div id="pveNodesBox" style="color: var(--hud-dim);">加载 PVE 节点...</div>
            </div>
          </div>
        ` : `
          <div class="p-4 border space-y-3" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="font-mono text-xs font-bold" style="color: var(--hud-white);">全局告警阈值</div>
            <div class="grid grid-cols-1 md:grid-cols-3 gap-4 font-mono text-xs">
              <label class="block">CPU 告警 (%): <input id="thCpu" type="number" min="40" max="99" value="${state.alertThresholds.cpu}" ${isSuper ? '' : 'disabled'} class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
              <label class="block">内存告警 (%): <input id="thMem" type="number" min="40" max="99" value="${state.alertThresholds.mem}" ${isSuper ? '' : 'disabled'} class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
              <label class="block">硬盘告警 (%): <input id="thDisk" type="number" min="40" max="99" value="${state.alertThresholds.disk}" ${isSuper ? '' : 'disabled'} class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
            </div>
            ${isSuper ? `<button type="button" id="saveThresholdsBtn" class="min-h-[34px] px-4 py-1.5 border text-xs font-mono" style="border-color: var(--hud-line-strong); color: var(--hud-white);">保存告警策略</button>` : `<div class="font-mono text-xs" style="color: var(--hud-dim);">普通管理员无权修改全局告警阈值</div>`}
          </div>
        `}
      `;

      document.getElementById('refreshClusterBtn')?.addEventListener('click', async () => {
        await hydrateBackendState();
        renderClusterModule();
      });
      if (!window.__clusterPollTimer) {
        window.__clusterPollTimer = setInterval(async () => {
          if (state.currentView === 'hud' && state.hudActiveMod === 'cluster') {
            await hydrateBackendState();
            renderClusterModule();
          }
        }, 10000);
      }
      root.querySelectorAll('[data-edit-remark]').forEach(btn => btn.addEventListener('click', async () => {
        const nid = btn.dataset.editRemark;
        if (!nid) return;
        const nextRemark = prompt('输入节点自定义备注 (留空清除)：', btn.dataset.curRemark || '');
        if (nextRemark === null) return;
        const r = await apiJson(`/api/v1/cluster/nodes/${encodeURIComponent(nid)}`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ remark: nextRemark.trim() })
        });
        if (r.ok) {
          showToast('节点备注已更新', 'ok');
          await hydrateBackendState();
          renderClusterModule();
          if (state.activeModule === 'compute') renderHudSecondaryCol('compute');
        } else showToast(r.error || '更新备注失败', 'warn');
      }));
      root.querySelectorAll('[data-del-node]').forEach(btn => btn.addEventListener('click', async () => {
        const nid = btn.dataset.delNode;
        if (!nid || !confirm(`确认从集群移除节点 ${nid} ?`)) return;
        const r = await apiJson(`/api/v1/cluster/nodes/${encodeURIComponent(nid)}`, { method: 'DELETE' });
        if (r.ok) { showToast('已移除集群节点', 'ok'); await hydrateBackendState(); renderClusterModule(); }
        else showToast(r.error || '删除失败', 'warn');
      }));
      root.querySelectorAll('[data-node-ssh]').forEach(btn => btn.addEventListener('click', () => {
        openNodeWebSshModal(btn.dataset.nodeSsh, btn.dataset.nodeName);
      }));
      root.querySelectorAll('[data-node-files]').forEach(btn => btn.addEventListener('click', () => {
        state.fileBrowserNodeId = btn.dataset.nodeFiles || '';
        state.toolboxSubTab = 'files';
        openHudModule('toolbox');
      }));

      if (sub === 'nodes') {
        apiJson('/api/v1/nodes/power-cost').then(r => {
          const el = document.getElementById('powerCostSummary');
          if (el && r.ok) {
            const perNode = Array.isArray(r.nodes) && r.nodes.length
              ? '<div class="mt-1 space-y-0.5 text-[11px]" style="color:var(--hud-dim);">' + r.nodes.map(nd => `<div>${escapeHtml(nd.name)}: ${nd.watts}W · ${nd.monthlyKwh} kWh/月 · ¥${nd.monthlyCostCny}</div>`).join('') + '</div>'
              : '';
            el.innerHTML = `<div>总功耗 ~${r.totalWatts}W (GPU ${r.gpuWatts}W) · 月均 ${r.monthlyKwh} kWh · 约 ¥${r.monthlyCostCny}/月</div>${perNode}`;
          }
        });
        document.getElementById('wolSendBtn')?.addEventListener('click', async () => {
          const mac = document.getElementById('wolMacInp')?.value.trim();
          if (!mac) return;
          const r = await apiJson('/api/v1/nodes/wol', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ mac }) });
          showToast(r.ok ? `已广播 WOL 魔术包 -> ${mac}` : (r.error || '发送失败'), r.ok ? 'ok' : 'warn');
        });
        apiJson('/api/v1/pve/nodes').then(r => {
          const box = document.getElementById('pveNodesBox');
          if (!box) return;
          const list = r.pveNodes || [];
          box.innerHTML = list.length ? list.map(p => `
            <div class="flex items-center justify-between gap-2 py-1 border-b" style="border-color: var(--hud-line);">
              <span class="truncate" style="color: var(--hud-white);">${escapeHtml(p.name)} (${escapeHtml(p.nodeName)})</span>
              <div class="flex items-center gap-2 shrink-0">
                <a href="${escapeHtml(p.apiUrl)}" target="_blank" rel="noopener" class="underline" style="color: var(--hud-teal);">打开原生 PVE</a>
                <button type="button" data-edit-pve="${escapeHtml(p.id)}" class="px-1.5 py-0.5 border border-sky-500/60 text-sky-400 text-[10px]">编辑 Token</button>
                <button type="button" data-del-pve="${escapeHtml(p.id)}" class="px-1.5 py-0.5 border border-rose-500/60 text-rose-400 text-[10px]">删除</button>
              </div>
            </div>
          `).join('') : '暂无 PVE 节点';
          box.querySelectorAll('[data-edit-pve]').forEach(btn => btn.addEventListener('click', async () => {
            const pid = btn.dataset.editPve;
            const tokId = prompt('输入新的 PVEAPIToken ID (支持完整 user@pam!token=secret 或仅 ID)');
            if (!tokId) return;
            const tokSec = tokId.includes('=') ? '' : (prompt('输入 Token Secret') || '');
            const ur = await apiJson(`/api/v1/pve/nodes/${encodeURIComponent(pid)}`, {
              method: 'PUT', headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ tokenId: tokId, tokenSecret: tokSec })
            });
            if (ur.ok) { showToast('PVE Token 已更新', 'ok'); renderClusterModule(); }
            else showToast(ur.error || '更新失败', 'warn');
          }));
          box.querySelectorAll('[data-del-pve]').forEach(btn => btn.addEventListener('click', async () => {
            const pid = btn.dataset.delPve;
            const dr = await apiJson(`/api/v1/pve/nodes/${encodeURIComponent(pid)}`, { method: 'DELETE' });
            if (dr.ok) { showToast('已删除 PVE 节点', 'ok'); renderClusterModule(); }
            else showToast(dr.error || '删除失败', 'warn');
          }));
        });
        document.getElementById('addPveNodeBtn')?.addEventListener('click', () => {
          openModal('接入 Proxmox VE 节点', `
            <form id="addPveForm" class="space-y-3 font-mono text-xs">
              <input id="pveName" required placeholder="名称如 daben-pve" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <input id="pveUrl" required placeholder="https://192.168.12.2:8006" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <input id="pveNodeName" value="pve" placeholder="PVE 节点名" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <input id="pveTokId" required placeholder="PVEAPIToken ID (user@pam!token)" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <input id="pveTokSec" required placeholder="Token Secret" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <button type="submit" class="px-4 py-1.5 bg-white text-black font-bold">保存 PVE 节点</button>
            </form>
          `);
          document.getElementById('addPveForm')?.addEventListener('submit', async e => {
            e.preventDefault();
            const r = await apiJson('/api/v1/pve/nodes', {
              method: 'POST', headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                name: document.getElementById('pveName').value.trim(),
                apiUrl: document.getElementById('pveUrl').value.trim(),
                nodeName: document.getElementById('pveNodeName').value.trim(),
                tokenId: document.getElementById('pveTokId').value.trim(),
                tokenSecret: document.getElementById('pveTokSec').value.trim()
              })
            });
            closeModal();
            if (r.ok) renderClusterModule();
            else showToast(r.error || '添加失败', 'warn');
          });
        });
      }

      const addBtn = document.getElementById('addNodeBtn');
      if (addBtn) addBtn.addEventListener('click', () => {
        openModal('接入 CyanBox 集群节点', `
          <form id="addNodeModalForm" class="space-y-3 font-mono text-xs">
            <div><label class="block text-zinc-400 mb-1">节点名称</label><input id="nodeNameInp" required placeholder="如 dianxin-node-01" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white" /></div>
            <div><label class="block text-zinc-400 mb-1">节点控制面地址</label><input id="nodeAddrInp" required placeholder="http://118.181.137.164:8090" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white" /></div>
            <div><label class="block text-zinc-400 mb-1">Ed25519 公钥 (可选)</label><input id="nodeKeyInp" placeholder="自动或填入节点公钥" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white" /></div>
            <div class="flex justify-end gap-2 pt-2"><button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border border-zinc-700 text-zinc-300">取消</button><button type="submit" class="px-4 py-1.5 bg-white text-black font-bold">确认接入</button></div>
          </form>
        `);
        document.getElementById('addNodeModalForm').addEventListener('submit', async e => {
          e.preventDefault();
          const res = await apiJson('/api/v1/cluster/nodes', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              name: document.getElementById('nodeNameInp').value.trim(),
              address: document.getElementById('nodeAddrInp').value.trim(),
              public_key: document.getElementById('nodeKeyInp').value.trim() || null
            })
          });
          document.getElementById('modalCloseBtn').click();
          if (res.ok) { await hydrateBackendState(); renderClusterModule(); }
          else showToast(res.error || '接入节点失败', 'warn');
        });
      });

      const saveTh = document.getElementById('saveThresholdsBtn');
      if (saveTh) saveTh.addEventListener('click', async () => {
        state.alertThresholds = {
          cpu: Number(document.getElementById('thCpu').value) || 85,
          mem: Number(document.getElementById('thMem').value) || 90,
          disk: Number(document.getElementById('thDisk').value) || 88
        };
        await apiJson('/api/v1/notifications', {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ alert_cpu: state.alertThresholds.cpu, alert_mem: state.alertThresholds.mem, alert_disk: state.alertThresholds.disk })
        });
        saveState();
        notifyEvent('集群', '节点告警阈值策略已持久化保存', 'ok');
      });
    }

    function openNodeWebSshModal(nodeId, nodeName) {
      openModal(`节点 Web SSH · ${nodeName || nodeId}`, `
        <div class="space-y-2 font-mono text-xs">
          <div id="nodeSshStatus" class="text-[11px]" style="color: var(--hud-teal);">正在连接 /api/v1/nodes/${escapeHtml(nodeId)}/tty/ws ...</div>
          <div id="nodeSshMount" class="w-full h-[380px] border bg-black p-1" style="border-color: var(--hud-line);"></div>
        </div>
      `);
      const mount = document.getElementById('nodeSshMount');
      const statusEl = document.getElementById('nodeSshStatus');
      const wsProto = location.protocol === 'https:' ? 'wss://' : 'ws://';
      const tokenQ = state.apiToken ? `?token=${encodeURIComponent(state.apiToken)}` : '';
      const wsUrl = `${wsProto}${location.host}/api/v1/nodes/${encodeURIComponent(nodeId)}/tty/ws${tokenQ}`;
      if (window.Terminal) {
        const term = new window.Terminal({ cols: 100, rows: 22, theme: { background: '#05080b' }, fontSize: 12 });
        term.open(mount);
        const ws = new WebSocket(wsUrl);
        ws.binaryType = 'arraybuffer';
        ws.onopen = () => {
          if (statusEl) statusEl.textContent = '已连接节点交互终端';
          ws.send(JSON.stringify({ type: 'resize', cols: term.cols, rows: term.rows }));
        };
        ws.onmessage = async e => {
          if (typeof e.data === 'string') term.write(e.data);
          else if (e.data instanceof ArrayBuffer) term.write(new Uint8Array(e.data));
          else if (e.data instanceof Blob) term.write(new Uint8Array(await e.data.arrayBuffer()));
        };
        ws.onerror = () => { if (statusEl) statusEl.textContent = 'WebSocket 连接失败'; };
        ws.onclose = () => { if (statusEl) statusEl.textContent = '终端会话已关闭'; };
        term.onData(d => { if (ws.readyState === 1) ws.send(d); });
        term.onResize(sz => { if (ws.readyState === 1) ws.send(JSON.stringify({ type: 'resize', cols: sz.cols, rows: sz.rows })); });
      } else if (mount) {
        mount.innerHTML = `<div class="p-3 text-amber-400">xterm.js 未加载，WebSocket 地址: ${escapeHtml(wsUrl)}</div>`;
      }
    }

