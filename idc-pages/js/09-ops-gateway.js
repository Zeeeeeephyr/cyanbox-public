    /* ---------------------------------------------------------------
       8b. VIEW 2: MODULES 7-11 (WUYUAN, DATABASES, TOOLBOX, BACKUP)
       --------------------------------------------------------------- */
    let wuyuanViewTab = 'panel';
    let wuyuanStatusCache = null;

    async function refreshWuyuanStatus() {
      const res = await apiJson('/api/v1/wuyuan/status');
      if (res.ok && res.status) wuyuanStatusCache = res.status;
      return wuyuanStatusCache;
    }

    function renderWuyuanModule() {
      const root = document.getElementById('hud-mod-wuyuan');
      const isDirect = state.wuyuanMode === 'direct2053';
      const st = wuyuanStatusCache || {};
      const procs = st.processes || {};
      const diag = st.diagnostics || {};
      const apiKey = st.api_key || '未就绪';
      const ssoUser = st.sso_user || 'admin';
      const ssoPass = st.sso_password || '';
      const prefixVal = st.prefix || 'cyanbox';
      const loginUrl = st.proxy_url || `https://${prefixVal}-commons.3417087.xyz`;
      const exposed = Array.isArray(st.exposed_ports) ? st.exposed_ports : [];

      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">无垣单网关内网穿透</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">原生 WuYuan Web UI（127.0.0.1:19527）· 鉴权由 Tinyauth 边缘统一接管</p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <div class="flex items-center gap-1 border p-0.5 font-mono text-xs" style="border-color: var(--hud-line-strong);">
              <button type="button" data-wy-vtab="panel" class="px-2.5 py-1 ${wuyuanViewTab === 'panel' ? 'font-bold' : 'opacity-60'}" style="background:${wuyuanViewTab === 'panel' ? 'var(--hud-white)' : 'transparent'};color:${wuyuanViewTab === 'panel' ? 'var(--hud-bg)' : 'var(--hud-white)'};">完整控制台</button>
              <button type="button" data-wy-vtab="native" class="px-2.5 py-1 ${wuyuanViewTab === 'native' ? 'font-bold' : 'opacity-60'}" style="background:${wuyuanViewTab === 'native' ? 'var(--hud-white)' : 'transparent'};color:${wuyuanViewTab === 'native' ? 'var(--hud-bg)' : 'var(--hud-white)'};">原生嵌入</button>
            </div>
            <button type="button" id="wyOpenNativeBtn" class="px-3 py-1.5 border font-mono text-xs font-bold" style="border-color: var(--hud-teal); color: var(--hud-teal);">新标签页打开原生无垣 UI</button>
            <div class="flex items-center gap-1 border p-0.5 font-mono text-xs" style="border-color: var(--hud-line-strong);">
              <button type="button" data-wy-mode="direct2053" class="px-3 py-1 ${isDirect ? 'font-bold' : 'opacity-60'}" style="background:${isDirect ? 'var(--hud-white)' : 'transparent'};color:${isDirect ? 'var(--hud-bg)' : 'var(--hud-white)'};">直连 2053 (50 Mbps)</button>
              <button type="button" data-wy-mode="cfTunnel" class="px-3 py-1 ${!isDirect ? 'font-bold' : 'opacity-60'}" style="background:${!isDirect ? 'var(--hud-white)' : 'transparent'};color:${!isDirect ? 'var(--hud-bg)' : 'var(--hud-white)'};">CF Tunnel (~35 Mbps)</button>
            </div>
          </div>
        </div>

        ${wuyuanViewTab === 'native' ? `
          <div class="border flex flex-col" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="px-3 py-2 border-b flex items-center justify-between font-mono text-xs" style="border-color: var(--hud-line);">
              <span style="color: var(--hud-teal);">原生 WuYuan Web UI (/_wuyuan/)</span>
              <a href="/_wuyuan/" target="_blank" rel="noopener" class="px-2.5 py-1 border text-[11px]" style="border-color: var(--hud-line-strong); color: var(--hud-white);">新窗口打开</a>
            </div>
            <iframe src="/_wuyuan/" title="WuYuan Native Web UI" class="w-full h-[600px] border-0 bg-black"></iframe>
          </div>
        ` : `
        <div class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <span class="px-2 py-0.5 border ${procs.caddy ? 'border-emerald-500/60 text-emerald-400' : 'border-zinc-700 text-zinc-400'}">caddy:${procs.caddy ? 'UP' : 'DOWN'}</span>
              <span class="px-2 py-0.5 border ${procs.tinyauth ? 'border-emerald-500/60 text-emerald-400' : 'border-zinc-700 text-zinc-400'}">tinyauth:${procs.tinyauth ? 'UP' : 'DOWN'}</span>
              <span class="px-2 py-0.5 border ${procs.cloudflared ? 'border-emerald-500/60 text-emerald-400' : 'border-zinc-700 text-zinc-400'}">cloudflared:${procs.cloudflared ? 'UP' : 'DOWN'}</span>
              <span class="px-2 py-0.5 border" style="border-color: var(--hud-line); color: var(--hud-teal);">公网 IPv4: ${escapeHtml(diag.detected_ipv4 || '检测中')}</span>
            </div>
            <div class="flex flex-wrap gap-1.5">
              <button type="button" data-wy-act="restart" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">重启服务</button>
              <button type="button" data-wy-act="retest" class="px-2.5 py-1 border" style="border-color: var(--hud-line);">手动复测</button>
              <button type="button" data-wy-act="force_v4" class="px-2.5 py-1 border" style="border-color: var(--hud-line);">强行 V4 直连</button>
              <button type="button" data-wy-act="force_v6" class="px-2.5 py-1 border" style="border-color: var(--hud-line);">强行 V6 直连</button>
              <button type="button" data-wy-act="stop" class="px-2.5 py-1 border border-rose-500/50 text-rose-400">停止</button>
            </div>
          </div>
          ${st.mode_reason ? `<div class="text-[11px] opacity-80">${escapeHtml(st.mode_reason)}</div>` : ''}
          <div class="grid grid-cols-1 md:grid-cols-4 gap-3 pt-1">
            <div class="p-3 border" style="border-color: var(--hud-line); background: var(--hud-bg);">
              <div class="text-[10px] opacity-60">节点前缀</div>
              <div class="font-bold mt-1" style="color: var(--hud-white);">${escapeHtml(prefixVal)}</div>
            </div>
            <div class="p-3 border" style="border-color: var(--hud-line); background: var(--hud-bg);">
              <div class="text-[10px] opacity-60">无垣登录入口</div>
              <a href="${escapeHtml(loginUrl)}" target="_blank" rel="noopener" class="block truncate mt-1 text-sky-400 hover:underline">${escapeHtml(loginUrl)}</a>
            </div>
            <div class="p-3 border" style="border-color: var(--hud-line); background: var(--hud-bg);">
              <div class="text-[10px] opacity-60">API Key</div>
              <div class="flex items-center justify-between gap-1 mt-1">
                <span class="truncate" style="color: var(--hud-white);">${escapeHtml(apiKey)}</span>
                <button type="button" data-wy-copy="${escapeHtml(apiKey)}" data-wy-label="API Key" class="underline shrink-0" style="color: var(--hud-teal);">复制</button>
              </div>
            </div>
            <div class="p-3 border" style="border-color: var(--hud-line); background: var(--hud-bg);">
              <div class="text-[10px] opacity-60">SSO 账号 / 密码</div>
              <div class="flex items-center justify-between gap-1 mt-1">
                <span class="truncate" style="color: var(--hud-white);">${escapeHtml(ssoUser)} / ${escapeHtml(ssoPass || '••••')}</span>
                <button type="button" data-wy-copy="${escapeHtml(ssoUser + ' / ' + ssoPass)}" data-wy-label="SSO 凭据" class="underline shrink-0" style="color: var(--hud-teal);">复制</button>
              </div>
            </div>
          </div>
        </div>

        <form id="wyAddForm" class="p-4 border grid grid-cols-1 md:grid-cols-12 gap-2 font-mono text-xs items-center" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <input id="wyName" type="text" placeholder="服务名称如 Jupyter" required class="md:col-span-3 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
          <select id="wyProto" class="md:col-span-2 px-2 py-2 border bg-black text-white" style="border-color: var(--hud-line);">
            <option value="http">HTTP (Web)</option><option value="tcp">TCP (SSH/RDP)</option>
          </select>
          <input id="wyPort" type="number" min="1" max="65535" placeholder="服务端口如 8888" required class="md:col-span-2 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
          <input id="wyPrefix" type="text" placeholder="子域名前缀" class="md:col-span-2 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
          <label class="md:col-span-1 flex items-center gap-1.5 cursor-pointer select-none">
            <input id="wyPublicChk" type="checkbox" class="accent-teal-400" />
            <span>Public</span>
          </label>
          <button type="submit" class="md:col-span-2 min-h-[36px] font-bold" style="background: var(--hud-white); color: var(--hud-bg);">上线</button>
        </form>

        <div class="border overflow-x-auto" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <table class="w-full text-left font-mono text-xs">
            <thead>
              <tr class="border-b" style="border-color: var(--hud-line); color: var(--hud-dim);">
                <th class="p-3">服务 / 前缀</th><th class="p-3">协议</th><th class="p-3">访问链接 (代理 / 免登)</th><th class="p-3">Tinyauth 访问策略</th><th class="p-3 text-right">操作</th>
              </tr>
            </thead>
            <tbody class="divide-y" style="border-color: var(--hud-line);">
              ${state.wuyuanRules.map(r => {
                const isPublic = (r.policy || r.auth) === 'public';
                const matchExp = exposed.find(x => Number(x.port) === Number(r.port));
                const proxyUrl = (matchExp && matchExp.proxy_url) || r.publicUrl || ('https://' + (r.subdomain || ''));
                const tokenUrl = (matchExp && matchExp.token_url) || (apiKey && apiKey !== '未就绪' ? `${proxyUrl}/?token=${encodeURIComponent(apiKey)}` : proxyUrl);
                return `
                  <tr>
                    <td class="p-3">
                      <div class="font-bold" style="color:var(--hud-white);">${escapeHtml(r.name)}</div>
                      <div class="text-[10px]" style="color:var(--hud-dim);">${escapeHtml(r.cli || 'commons expose')}</div>
                    </td>
                    <td class="p-3 uppercase">${escapeHtml(r.proto)}</td>
                    <td class="p-3 space-y-1">
                      <div class="flex items-center gap-2">
                        <a href="${escapeHtml(proxyUrl)}" target="_blank" rel="noopener" class="text-sky-400 hover:underline">代理: ${escapeHtml(r.subdomain || proxyUrl)}</a>
                        <a href="${escapeHtml(tokenUrl)}" target="_blank" rel="noopener" class="px-1.5 py-0.5 border border-teal-500/50 text-teal-400 text-[10px] hover:underline">免登 ?token=</a>
                      </div>
                    </td>
                    <td class="p-3">
                      <button type="button" data-wy-policy="${r.id}" class="px-2.5 py-1 border text-[11px] font-bold transition-colors ${isPublic ? 'border-amber-500/70 text-amber-300 bg-amber-500/10' : 'border-emerald-500/70 text-emerald-400 bg-emerald-500/10'}">
                        ${isPublic ? '公开直通 (public)' : 'Tinyauth 鉴权 (protected)'}
                      </button>
                    </td>
                    <td class="p-3 text-right">
                      <button type="button" data-wy-del="${r.id}" class="text-zinc-500 hover:text-red-400">下线</button>
                    </td>
                  </tr>
                `;
              }).join('')}
            </tbody>
          </table>
        </div>

        <div class="p-4 border space-y-2.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <div class="font-mono text-xs font-bold" style="color: var(--hud-white);">待审批域名工单 (${state.pendingDomains.length})</div>
          ${state.pendingDomains.length ? state.pendingDomains.map(pd => `
            <div class="flex flex-wrap items-center justify-between gap-2 p-2.5 border font-mono text-xs" style="border-color: var(--hud-line);">
              <span>${escapeHtml(pd.domain)} (${escapeHtml(pd.applicant)})</span>
              <div class="flex gap-2">
                <button type="button" data-pd-ok="${pd.id}" class="px-2.5 py-1 border border-emerald-500/60 text-emerald-400">批准签发</button>
                <button type="button" data-pd-no="${pd.id}" class="px-2.5 py-1 border border-red-500/60 text-red-400">驳回</button>
              </div>
            </div>
          `).join('') : `<div class="font-mono text-xs" style="color: var(--hud-dim);">暂无待审批域名</div>`}
        </div>
        `}
      `;

      if (!wuyuanStatusCache) {
        refreshWuyuanStatus().then(res => { if (res) renderWuyuanModule(); });
      }
      document.getElementById('wyOpenNativeBtn')?.addEventListener('click', () => {
        window.open('/_wuyuan/', '_blank', 'noopener');
      });
      root.querySelectorAll('[data-wy-copy]').forEach(b => b.addEventListener('click', () => {
        copyText(b.dataset.wyCopy, b.dataset.wyLabel || '内容');
      }));
      root.querySelectorAll('[data-wy-act]').forEach(b => b.addEventListener('click', async () => {
        const action = b.dataset.wyAct;
        const res = await apiJson('/api/v1/wuyuan/action', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ action })
        });
        if (res.ok) {
          showToast(`已执行无垣操作: ${action}`, 'ok');
          await refreshWuyuanStatus();
          renderWuyuanModule();
        } else {
          showToast(res.error || `操作 ${action} 失败`, 'warn');
        }
      }));

      root.querySelectorAll('[data-wy-vtab]').forEach(b => b.addEventListener('click', () => {
        wuyuanViewTab = b.dataset.wyVtab;
        renderWuyuanModule();
      }));

      root.querySelectorAll('[data-wy-mode]').forEach(b => b.addEventListener('click', async () => {
        const mode = b.dataset.wyMode;
        const res = await apiJson('/api/v1/gateway/mode', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ mode })
        });
        state.wuyuanMode = res.mode || mode;
        state.switches.direct50m = state.wuyuanMode === 'direct2053';
        saveState(); renderWuyuanModule();
      }));
      root.querySelectorAll('[data-wy-policy]').forEach(b => b.addEventListener('click', async () => {
        const r = state.wuyuanRules.find(x => x.id === b.dataset.wyPolicy);
        if (!r) return;
        const curr = (r.policy || r.auth) === 'public' ? 'public' : 'protected';
        const nextPolicy = curr === 'public' ? 'protected' : 'public';
        try {
          const res = await fetch('/api/v1/wuyuan/policy', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ id: r.id, port: r.port, policy: nextPolicy })
          });
          const data = await res.json();
          if (data.ok) {
            r.policy = nextPolicy;
            const inst = state.instances.find(i => i.id === r.instanceId);
            if (inst && inst.ports) {
              const p = inst.ports.find(x => Number(x.port) === Number(r.port));
              if (p) p.policy = nextPolicy;
            }
            saveState(); renderWuyuanModule();
            notifyEvent('访问策略', `已执行 ${data.cli || ('commons policy ' + (r.port || '') + ' ' + nextPolicy)}`, 'ok');
          }
        } catch (e) { showToast('切换访问策略失败', 'warn'); }
      }));
      root.querySelectorAll('[data-wy-del]').forEach(b => b.addEventListener('click', async () => {
        const delId = b.dataset.wyDel;
        await apiJson(`/api/v1/gateway/rules?id=${encodeURIComponent(delId)}`, { method: 'DELETE' });
        const removed = state.wuyuanRules.find(x => x.id === delId);
        state.wuyuanRules = state.wuyuanRules.filter(x => x.id !== delId);
        if (removed) {
          const inst = state.instances.find(i => i.id === removed.instanceId);
          const p = inst?.ports?.find(x => Number(x.port) === Number(removed.port));
          if (p) p.online = false;
        }
        renderWuyuanModule();
      }));
      document.getElementById('wyAddForm')?.addEventListener('submit', async e => {
        e.preventDefault();
        const name = document.getElementById('wyName').value.trim();
        const proto = document.getElementById('wyProto').value;
        const port = Number(document.getElementById('wyPort').value);
        const prefix = document.getElementById('wyPrefix').value.trim() || name.toLowerCase().replace(/[^a-z0-9]/g, '').slice(0, 8) || 'app';
        const isPublic = !!document.getElementById('wyPublicChk')?.checked;
        try {
          const res = await fetch('/api/v1/wuyuan/expose', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ instanceId: 'manual', instanceName: prefix, port, proto, target: `127.0.0.1:${10000 + (port % 50000)}`, label: name, policy: isPublic ? 'public' : 'protected' })
          });
          const data = await res.json();
          if (data.ok && data.rule) {
            state.wuyuanRules.unshift(data.rule);
            saveState(); renderWuyuanModule();
            notifyEvent('网关', `已执行 ${data.rule.cli} -> ${data.rule.subdomain}`, 'ok');
          }
        } catch (err) { showToast('添加穿透失败', 'warn'); }
      });
      root.querySelectorAll('[data-pd-ok]').forEach(b => b.addEventListener('click', async () => {
        const res = await apiJson('/api/v1/storefront/approve', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ id: b.dataset.pdOk, action: 'approve' })
        });
        if (res.ok) {
          await hydrateBackendState();
          renderWuyuanModule();
          notifyEvent('审批', `已批准并签发域名工单`, 'ok');
        } else showToast(res.error || '审批签发失败', 'warn');
      }));
      root.querySelectorAll('[data-pd-no]').forEach(b => b.addEventListener('click', async () => {
        const res = await apiJson('/api/v1/storefront/approve', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ id: b.dataset.pdNo, action: 'reject' })
        });
        if (res.ok) {
          await hydrateBackendState();
          renderWuyuanModule();
        } else showToast(res.error || '驳回工单失败', 'warn');
      }));
    }

    let revealedDbIds = {};
    window.openDbAdminModal = function (dbId) {
      const d = state.databases.find(x => x.id === dbId) || state.databases[0];
      if (!d) return;
      const src = `/_db/${encodeURIComponent(d.id)}/?tool=${encodeURIComponent(d.tool)}&engine=${encodeURIComponent(d.engine)}&host=${encodeURIComponent(d.host)}`;
      openModal(`${d.tool} 可视化管理 · ${d.engine} (${d.db})`, `
        <div class="space-y-3">
          <div class="flex items-center justify-between font-mono text-xs text-zinc-400">
            <span>路径: ${escapeHtml(src)} · 宿主: ${escapeHtml(d.host)}</span>
            <span>内嵌 iframe 工作台</span>
          </div>
          <iframe src="${src}" class="w-full h-[520px] border border-zinc-800 bg-black"></iframe>
        </div>
      `);
    };

    function renderDatabasesModule() {
      const root = document.getElementById('hud-mod-databases');
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">数据库与可视化管理</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">支持 MySQL / PostgreSQL / Redis · 内嵌 WhoDB 与 DbGate 管理面板</p>
          </div>
          <button type="button" id="refreshDatabasesBtn" class="min-h-[34px] px-3 py-1.5 border text-xs font-mono" style="border-color: var(--hud-teal); color: var(--hud-teal);">刷新</button>
        </div>

        <form id="dbCreateForm" class="p-4 border grid grid-cols-1 md:grid-cols-12 gap-2 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <select id="dbEngine" class="md:col-span-2 px-2 py-2 border bg-black text-white" style="border-color: var(--hud-line);">
            <option value="PostgreSQL">PostgreSQL</option><option value="MySQL">MySQL</option><option value="Redis">Redis</option>
          </select>
          <input id="dbName" type="text" placeholder="库名如 analytics_db" required class="md:col-span-3 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
          <input id="dbNote" type="text" placeholder="备注说明" class="md:col-span-3 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
          <select id="dbTool" class="md:col-span-2 px-2 py-2 border bg-black text-white" style="border-color: var(--hud-line);">
            <option value="WhoDB">WhoDB</option><option value="DbGate">DbGate</option>
          </select>
          <button type="submit" class="md:col-span-2 min-h-[36px] font-bold" style="background: var(--hud-white); color: var(--hud-bg);">新建实例</button>
        </form>

        <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
          ${state.databases.map(d => {
            const shown = !!revealedDbIds[d.id];
            return `
              <div class="p-4 border space-y-2.5 font-mono text-xs hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div class="flex items-center justify-between">
                  <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(d.engine)} · ${escapeHtml(d.db)}</span>
                  <span class="px-1.5 py-0.5 border text-[10px]" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(d.tool)}</span>
                </div>
                <div class="space-y-1.5" style="color: var(--hud-text);">
                  <div class="flex justify-between gap-2"><span style="color:var(--hud-dim)">地址:</span><span>${escapeHtml(d.host)} <button type="button" onclick="copyText('${escapeHtml(d.host)}','地址')" class="underline ml-1">复制</button></span></div>
                  <div class="flex justify-between gap-2"><span style="color:var(--hud-dim)">用户:</span><span>${escapeHtml(d.user)} <button type="button" onclick="copyText('${escapeHtml(d.user)}','用户')" class="underline ml-1">复制</button></span></div>
                  <div class="flex justify-between gap-2"><span style="color:var(--hud-dim)">密码:</span><span>${shown ? escapeHtml(d.pass) : '••••••••••••'} <button type="button" data-db-eye="${d.id}" class="underline ml-1">${shown ? '隐藏' : '查看'}</button> <button type="button" onclick="copyText('${escapeHtml(d.pass)}','密码')" class="underline ml-1">复制</button></span></div>
                  <div class="flex justify-between gap-2"><span style="color:var(--hud-dim)">备注:</span><span>${escapeHtml(d.note)}</span></div>
                  <div class="flex justify-between gap-2"><span style="color:var(--hud-dim)">时间:</span><span>${escapeHtml(d.created)}</span></div>
                </div>
                <div class="flex items-center gap-2 mt-2">
                  <a href="/api/v1/databases/${encodeURIComponent(d.id)}/whodb-login" target="_blank" rel="noopener"
                    class="min-h-[34px] flex-1 font-bold flex items-center justify-center" style="background: var(--hud-white); color: var(--hud-bg);">
                    打开可视化管理 (${escapeHtml(d.tool)})
                  </a>
                  <button type="button" data-db-del="${escapeHtml(d.id)}" class="min-h-[34px] px-3 border border-rose-500/70 text-rose-400 font-bold">一键删除</button>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      `;

      document.getElementById('refreshDatabasesBtn')?.addEventListener('click', async () => {
        await hydrateBackendState();
        renderDatabasesModule();
      });
      if (!window.__dbPollTimer) {
        window.__dbPollTimer = setInterval(async () => {
          if (state.currentView === 'hud' && state.hudActiveMod === 'databases') {
            await hydrateBackendState();
            renderDatabasesModule();
          }
        }, 10000);
      }
      root.querySelectorAll('[data-db-eye]').forEach(b => b.addEventListener('click', () => {
        const id = b.dataset.dbEye;
        revealedDbIds[id] = !revealedDbIds[id];
        renderDatabasesModule();
      }));
      root.querySelectorAll('[data-db-del]').forEach(b => b.addEventListener('click', async () => {
        const id = b.dataset.dbDel;
        const r = await apiJson(`/api/v1/databases/${encodeURIComponent(id)}`, { method: 'DELETE' });
        if (r.ok) {
          showToast('已删除数据库及关联容器', 'ok');
          await hydrateBackendState();
          renderDatabasesModule();
        } else showToast(r.error || '删除数据库失败', 'warn');
      }));

      document.getElementById('dbCreateForm').addEventListener('submit', async e => {
        e.preventDefault();
        const eng = document.getElementById('dbEngine').value;
        const name = document.getElementById('dbName').value.trim();
        const res = await apiJson('/api/v1/databases', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ engine: eng, name, tool: document.getElementById('dbTool').value })
        });
        if (res.ok && res.database) {
          await hydrateBackendState();
          renderDatabasesModule();
        } else showToast(res.error || '创建数据库失败', 'warn');
      });
    }

    let monacoInstance = null;
    function mountMonacoForFile(fileObj) {
      const mount = document.getElementById('monacoFileMount');
      if (!mount) return;
      if (monacoInstance) { try { monacoInstance.dispose(); } catch (e) {} monacoInstance = null; }
      const renderFallback = () => {
        mount.innerHTML = `<textarea id="fallbackFileEditor" class="w-full h-full p-3 font-mono text-xs bg-black text-zinc-100 border-0 focus:outline-none">${escapeHtml(fileObj.content)}</textarea>`;
      };
      if (window.require) {
        try {
          window.require.config({ paths: { vs: 'https://cdn.jsdelivr.net/npm/monaco-editor@0.52.2/min/vs' } });
          window.require(['vs/editor/editor.main'], function () {
            if (!document.getElementById('monacoFileMount')) return;
            mount.innerHTML = '';
            monacoInstance = window.monaco.editor.create(mount, {
              value: fileObj.content || '',
              language: fileObj.lang || 'plaintext',
              theme: state.hudTheme === 'light' ? 'vs' : 'vs-dark',
              fontFamily: '"JetBrains Mono", monospace',
              fontSize: 12,
              automaticLayout: true,
              minimap: { enabled: false }
            });
          }, renderFallback);
        } catch (e) { renderFallback(); }
      } else {
        renderFallback();
      }
    }

    window.openFileMonacoModal = async function (scope, filePath, onSaved, nodeId) {
      const nodeQ = nodeId ? `&nodeId=${encodeURIComponent(nodeId)}` : '';
      const file = await apiJson(`/api/v1/files/read?scope=${encodeURIComponent(scope)}&path=${encodeURIComponent(filePath)}${nodeQ}`);
      if (!file.ok) { showToast(file.error || '读取文件失败', 'warn'); return; }
      openModal(`Monaco 编辑器 · ${filePath}`, `
        <div class="flex flex-col h-[70vh] font-mono text-xs space-y-2">
          <div class="flex items-center justify-between gap-2 pb-2 border-b" style="border-color: var(--hud-line);">
            <span class="truncate font-bold" style="color: var(--hud-white);">${escapeHtml(scope)} : ${escapeHtml(filePath)}</span>
            <div class="flex items-center gap-2 shrink-0">
              <button type="button" id="fbMonacoBackBtn" class="px-3 py-1.5 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">返回</button>
              <button type="button" id="fbMonacoSaveBtn" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存</button>
            </div>
          </div>
          <div id="monacoFileMount" class="flex-1 min-h-0 w-full border" style="border-color: var(--hud-line);"></div>
        </div>
      `);
      mountMonacoForFile({ path: filePath, content: file.content || '' });
      document.getElementById('fbMonacoBackBtn')?.addEventListener('click', () => closeModal());
      document.getElementById('fbMonacoSaveBtn')?.addEventListener('click', async () => {
        const content = monacoInstance ? monacoInstance.getValue() : (document.getElementById('fallbackFileEditor')?.value || '');
        const res = await apiJson('/api/v1/files/write', {
          method: 'PUT', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ scope, path: filePath, content, nodeId: nodeId || undefined })
        });
        showToast(res.ok ? '已保存 ' + filePath : (res.error || '保存失败'), res.ok ? 'ok' : 'warn');
        if (res.ok && typeof onSaved === 'function') await onSaved();
      });
    };

    function mountFileManager(root, scope) {
      if (!root) return;
      let currentPath = '/';
      let parentPath = '/';

      function fmtSize(bytes, isDir) {
        if (isDir) return '-';
        const b = Number(bytes) || 0;
        if (b < 1024) return b + ' B';
        if (b < 1024 * 1024) return (b / 1024).toFixed(1) + ' KB';
        return (b / (1024 * 1024)).toFixed(2) + ' MB';
      }

      root.innerHTML = `
        <div class="border flex flex-col font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <div class="px-3 py-2 border-b flex flex-wrap items-center justify-between gap-2" style="border-color: var(--hud-line);">
            <div class="flex items-center gap-2 min-w-0">
              <span class="font-bold" style="color: var(--hud-white);">FileBrowser</span>
              <select data-fb-node class="px-2 py-0.5 border bg-black text-white text-[11px]" style="border-color: var(--hud-line);">
                <option value="">本机主控节点</option>
                ${(state.clusterNodes || []).map(n => {
                  const nid = n.id || n.nodeId || '';
                  return `<option value="${escapeHtml(nid)}" ${state.fileBrowserNodeId === nid ? 'selected' : ''}>${escapeHtml(n.name || nid)}</option>`;
                }).join('')}
              </select>
              <span class="px-1.5 py-0.5 border text-[10px]" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(scope)}</span>
              <span data-fb-cwd class="truncate font-bold" style="color: var(--hud-white);">/</span>
            </div>
            <div class="flex items-center gap-2">
              <label class="cursor-pointer px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">
                上传文件<input data-fb-upload type="file" class="hidden" />
              </label>
              <button type="button" data-fb-newfile class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">+ 新建文件</button>
              <button type="button" data-fb-refresh class="px-2.5 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">刷新</button>
            </div>
          </div>
          <div class="overflow-x-auto max-h-[560px] overflow-y-auto">
            <table class="w-full text-left font-mono text-xs tabular-nums">
              <thead>
                <tr class="border-b" style="border-color: var(--hud-line); color: var(--hud-dim); background: var(--hud-panel-2);">
                  <th class="p-2.5">Name</th><th class="p-2.5">Last Modified</th><th class="p-2.5">Size</th><th class="p-2.5 text-right">Actions</th>
                </tr>
              </thead>
              <tbody data-fb-tbody class="divide-y" style="border-color: var(--hud-line);"></tbody>
            </table>
          </div>
        </div>
      `;

      async function loadDir(path) {
        const nid = root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId || '';
        const nodeQ = nid ? `&nodeId=${encodeURIComponent(nid)}` : '';
        const data = await apiJson(`/api/v1/files/list?scope=${encodeURIComponent(scope)}&path=${encodeURIComponent(path)}${nodeQ}`);
        if (!data.ok) { showToast(data.error || '读取目录失败', 'warn'); return; }
        currentPath = data.path || '/';
        parentPath = data.parentPath || '/';
        root.querySelector('[data-fb-cwd]').textContent = currentPath;
        const tbody = root.querySelector('[data-fb-tbody]');
        const parentRow = `
          <tr class="hover:opacity-90 cursor-pointer" data-fb-dir="${escapeHtml(parentPath)}">
            <td class="p-2.5 font-bold" style="color: var(--hud-teal);">📁 ..</td>
            <td class="p-2.5" style="color: var(--hud-dim);">-</td>
            <td class="p-2.5" style="color: var(--hud-dim);">-</td>
            <td class="p-2.5 text-right" style="color: var(--hud-dim);">上级目录</td>
          </tr>
        `;
        const rows = (data.entries || []).map(e => {
          const icon = e.isDir ? '📁' : '📄';
          const mtime = e.modifiedAt ? window.formatUtc8(e.modifiedAt) : '-';
          return `
            <tr class="hover:opacity-90">
              <td class="p-2.5">
                <button type="button" ${e.isDir ? `data-fb-dir="${escapeHtml(e.path)}"` : `data-fb-edit="${escapeHtml(e.path)}"`} class="text-left font-bold hover:underline" style="color: var(--hud-white);">
                  ${icon} ${escapeHtml(e.name)}
                </button>
              </td>
              <td class="p-2.5" style="color: var(--hud-dim);">${escapeHtml(mtime)}</td>
              <td class="p-2.5" style="color: var(--hud-dim);">${fmtSize(e.size, e.isDir)}</td>
              <td class="p-2.5 text-right space-x-2">
                ${e.isDir ? `<button type="button" data-fb-dir="${escapeHtml(e.path)}" class="px-2 py-0.5 border" style="border-color: var(--hud-line);">打开</button>` : `
                  <button type="button" data-fb-edit="${escapeHtml(e.path)}" title="Monaco 编辑" class="px-2 py-0.5 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">✎</button>
                  <a href="/_files/${encodeURIComponent(scope)}${escapeHtml(e.path)}${(root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId) ? `?nodeId=${encodeURIComponent(root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId)}` : ''}" target="_blank" title="下载" class="px-2 py-0.5 border inline-block" style="border-color: var(--hud-line); color: var(--hud-teal);">⬇</a>
                `}
              </td>
            </tr>
          `;
        }).join('');
        tbody.innerHTML = parentRow + rows;

        tbody.querySelectorAll('[data-fb-dir]').forEach(el => el.addEventListener('click', () => loadDir(el.dataset.fbDir)));
        tbody.querySelectorAll('[data-fb-edit]').forEach(el => el.addEventListener('click', () => {
          const nid = root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId || '';
          window.openFileMonacoModal(scope, el.dataset.fbEdit, () => loadDir(currentPath), nid);
        }));
      }
      root.querySelector('[data-fb-node]')?.addEventListener('change', e => {
        state.fileBrowserNodeId = e.target.value || '';
        loadDir('/');
      });

      root.querySelector('[data-fb-refresh]')?.addEventListener('click', () => loadDir(currentPath));
      root.querySelector('[data-fb-newfile]')?.addEventListener('click', async () => {
        const fname = prompt('输入新文件名');
        if (!fname) return;
        const full = (currentPath === '/' ? '' : currentPath) + '/' + fname.replace(/^\/+/, '');
        const nid = root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId || '';
        const res = await apiJson('/api/v1/files/write', {
          method: 'PUT', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ scope, path: full, content: '', nodeId: nid || undefined })
        });
        if (res.ok) { await loadDir(currentPath); window.openFileMonacoModal(scope, full, () => loadDir(currentPath)); }
      });
      root.querySelector('[data-fb-upload]')?.addEventListener('change', async ev => {
        const file = ev.target.files[0];
        if (!file) return;
        const b64 = await new Promise((resolve, reject) => {
          const r = new FileReader();
          r.onload = () => resolve(String(r.result).split(',')[1]);
          r.onerror = reject;
          r.readAsDataURL(file);
        });
        const full = (currentPath === '/' ? '' : currentPath) + '/' + file.name;
        const nid = root.querySelector('[data-fb-node]')?.value || state.fileBrowserNodeId || '';
        const res = await apiJson('/api/v1/files/write', {
          method: 'PUT', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ scope, path: full, contentBase64: b64, nodeId: nid || undefined })
        });
        if (res.ok) { showToast('上传完成: ' + file.name, 'ok'); loadDir(currentPath); }
        else showToast(res.error || '上传失败', 'warn');
        ev.target.value = '';
      });

      loadDir('/');
    }

    let clamScanResult = '尚未执行本轮扫描';
    let toolboxNodeId = 'host';
    function renderToolboxNodeOptions() {
      const cyanNodes = (state.clusterNodes || []).filter(n => n.endpointUrl && !String(n.endpointUrl).endsWith(':8120'));
      return `<option value="host" ${toolboxNodeId === 'host' ? 'selected' : ''}>本机宿主机 (host)</option>` +
        cyanNodes.map(n => `<option value="${escapeHtml(n.id)}" ${toolboxNodeId === n.id ? 'selected' : ''}>远端节点: ${escapeHtml(n.name)} (${escapeHtml(n.id)})</option>`).join('');
    }
    function mountToolboxTerminal(nodeId) {
      const mount = document.getElementById('toolboxTermMount');
      const statusEl = document.getElementById('toolboxTermStatus');
      if (!mount) return;
      disposeActiveInstanceSessions();
      if (!window.Terminal) {
        mount.innerHTML = '<div class="p-4 font-mono text-xs text-zinc-400">xterm.js 加载中，请稍候...</div>';
        return;
      }
      const term = new window.Terminal({
        cursorBlink: true,
        fontFamily: '"JetBrains Mono", monospace',
        fontSize: 13,
        theme: { background: '#000000', foreground: '#e4e4e7', cursor: '#98e0cf' },
        rows: 24,
        cols: 100
      });
      term.open(mount);
      activeTtyTerm = term;
      const wsProto = location.protocol === 'https:' ? 'wss://' : 'ws://';
      const target = nodeId === 'host' ? 'local' : nodeId;
      const ws = new WebSocket(`${wsProto}${location.host}/api/v1/nodes/${encodeURIComponent(target)}/tty/ws`);
      ws.binaryType = 'arraybuffer';
      activeTtyWs = ws;
      ws.onopen = () => {
        if (statusEl) statusEl.textContent = `已连接 (${nodeId === 'host' ? '本机' : nodeId})`;
        ws.send(JSON.stringify({ type: 'resize', cols: term.cols, rows: term.rows }));
      };
      ws.onmessage = e => {
        if (typeof e.data === 'string') term.write(e.data);
        else term.write(new Uint8Array(e.data));
      };
      ws.onclose = () => { if (statusEl) statusEl.textContent = '已断开'; };
      term.onData(d => { if (ws.readyState === WebSocket.OPEN) ws.send(d); });
    }
    function renderToolboxModule() {
      const root = document.getElementById('hud-mod-toolbox');
      const sub = state.toolboxSubTab || 'files';

      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">工具箱 · ${{ files: '宿主机与远端节点文件管理', terminal: '跨节点远程终端', processes: '进程管理', clamav: '病毒查杀' }[sub]}</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">${sub === 'files' ? '内置 SFTPGo / dufs 双向文件传输 · 支持跨节点目录浏览与编辑' : sub === 'terminal' ? 'WebSocket + PTY 跨节点远程交互式终端' : sub === 'processes' ? '白话进程中文词典 · 实时信号终止' : 'ClamAV 实时恶意代码查杀引擎'}</p>
          </div>
          ${(sub === 'files' || sub === 'terminal' || sub === 'processes') ? `
            <select id="toolboxNodeSelect" class="px-3 py-1.5 border font-mono text-xs bg-black text-white" style="border-color: var(--hud-line-strong);">${renderToolboxNodeOptions()}</select>
          ` : ''}
        </div>

        ${sub === 'files' ? `
          <div id="hostFileManager"></div>
        ` : sub === 'terminal' ? `
          <div class="border flex flex-col" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="px-3 py-2 border-b flex items-center justify-between font-mono text-xs" style="border-color: var(--hud-line);">
              <span id="toolboxTermStatus" style="color: var(--hud-teal);">连接中...</span>
              <button type="button" id="toolboxTermReconnect" class="px-2.5 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">重连</button>
            </div>
            <div id="toolboxTermMount" class="w-full h-[500px] bg-black p-2"></div>
          </div>
        ` : sub === 'clamav' ? `
          <div class="p-5 border space-y-4 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div>
                <div class="text-sm font-bold" style="color: var(--hud-white);">ClamAV 实时恶意代码扫描引擎</div>
                <div class="mt-1" style="color: var(--hud-dim);">病毒库版本: daily-27482 · 守护进程 PID 1933</div>
              </div>
              <button type="button" id="runClamScanBtn" class="min-h-[36px] px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">立即扫描宿主机目录</button>
            </div>
            <div class="p-4 border text-emerald-400" style="background: var(--hud-panel-2); border-color: var(--hud-line);">${escapeHtml(clamScanResult)}</div>
          </div>
        ` : `
          <div class="border overflow-x-auto" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <table class="w-full text-left font-mono text-xs tabular-nums">
              <thead>
                <tr class="border-b" style="border-color: var(--hud-line); color: var(--hud-dim);">
                  <th class="p-3">PID</th><th class="p-3">进程名</th><th class="p-3">白话进程词典</th><th class="p-3">CPU%</th><th class="p-3">内存%</th><th class="p-3 text-right">操作</th>
                </tr>
              </thead>
              <tbody class="divide-y" style="border-color: var(--hud-line);">
                ${state.processes.map(p => `
                  <tr>
                    <td class="p-3">${p.pid}</td>
                    <td class="p-3 font-bold" style="color:var(--hud-white);">${escapeHtml(p.name)}</td>
                    <td class="p-3 font-sans text-xs" style="color:var(--hud-dim);">
                      <span class="px-1.5 py-0.5 mr-1.5 border text-[10px] font-mono ${p.level === 'critical' ? 'border-red-500/60 text-red-400' : p.level === 'suspicious' ? 'border-amber-500/60 text-amber-300' : 'border-zinc-700 text-zinc-400'}">${escapeHtml(p.level || 'normal')}</span>
                      ${escapeHtml(p.desc || PROCESS_DICTIONARY[p.name] || '系统后台守护进程')}
                    </td>
                    <td class="p-3">${p.cpu}%</td>
                    <td class="p-3">${p.memMb ?? p.mem ?? 0}M</td>
                    <td class="p-3 text-right">
                      <button type="button" data-kill-pid="${p.pid}" class="px-2 py-0.5 border border-red-500/60 text-red-400 hover:bg-red-500/10">${p.protected ? '受保护' : '结束'}</button>
                    </td>
                  </tr>
                `).join('')}
              </tbody>
            </table>
          </div>
        `}
      `;

      const nodeSel = document.getElementById('toolboxNodeSelect');
      if (nodeSel) nodeSel.addEventListener('change', async () => {
        toolboxNodeId = nodeSel.value || 'host';
        if (sub === 'processes') {
          const q = toolboxNodeId === 'host' ? '' : `?nodeId=${encodeURIComponent(toolboxNodeId)}`;
          const r = await apiJson(`/api/v1/processes${q}`);
          if (r.ok && Array.isArray(r.processes)) state.processes = r.processes;
        }
        renderToolboxModule();
      });

      if (sub === 'files') {
        const fileScope = toolboxNodeId === 'host' ? 'host' : `node:${toolboxNodeId}`;
        mountFileManager(document.getElementById('hostFileManager'), fileScope);
      } else if (sub === 'terminal') {
        mountToolboxTerminal(toolboxNodeId);
        document.getElementById('toolboxTermReconnect').addEventListener('click', () => mountToolboxTerminal(toolboxNodeId));
        return;
        const monacoBtn = document.getElementById('openMonacoQuickBtn');
        if (monacoBtn) monacoBtn.addEventListener('click', () => {
          const tomlFile = state.files.find(f => f.path.endsWith('wuyuan.toml')) || state.files[0];
          openModal('Monaco Editor · wuyuan.toml', `
            <div class="space-y-3">
              <div class="flex justify-between items-center font-mono text-xs text-zinc-400">
                <span>${escapeHtml(tomlFile.path)}</span>
                <button type="button" id="saveModalMonacoBtn" class="px-3 py-1.5 bg-white text-black font-bold">保存配置</button>
              </div>
              <div id="monacoFileMount" class="w-full h-[420px] border border-zinc-800"></div>
            </div>
          `);
          mountMonacoForFile(tomlFile);
          document.getElementById('saveModalMonacoBtn').addEventListener('click', () => {
            tomlFile.content = monacoInstance ? monacoInstance.getValue() : (document.getElementById('fallbackFileEditor')?.value || tomlFile.content);
            saveState();
            notifyEvent('文件', `已保存 ${tomlFile.path}`, 'ok');
          });
        });
      } else if (sub === 'clamav') {
        document.getElementById('runClamScanBtn').addEventListener('click', async () => {
          clamScanResult = '正在调用 ClamAV 扫描，请稍候...';
          renderToolboxModule();
          const res = await apiJson('/api/v1/security/clamav', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
          clamScanResult = res.output || res.error || JSON.stringify(res);
          renderToolboxModule();
        });
      } else {
        root.querySelectorAll('[data-kill-pid]').forEach(b => b.addEventListener('click', async () => {
          const pid = Number(b.dataset.killPid);
          const q = toolboxNodeId === 'host' ? '' : `?nodeId=${encodeURIComponent(toolboxNodeId)}`;
          const res = await apiJson(`/api/v1/processes/${pid}${q}`, { method: 'DELETE' });
          if (res.ok) {
            state.processes = state.processes.filter(x => x.pid !== pid);
            renderToolboxModule();
          } else {
            showToast(res.error || '终止进程失败', 'warn');
          }
        }));
      }
    }

    function renderBackupModule() {
      const root = document.getElementById('hud-mod-backup');
      const sub = state.backupSubTab || 'export';
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">备份与通知 · ${{ export: '快照与导出', channels: '通知渠道', logs: '实时事件日志' }[sub]}</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">支持本地压缩包 / S3 / Telegram Bot 导出 · Webhook 与 ntfy 安卓推送</p>
          </div>
          ${sub === 'export' ? `
            <div class="flex flex-wrap gap-2 font-mono text-xs">
              <button type="button" data-bk-target="本地压缩包" class="min-h-[34px] px-3 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">导出本地压缩包</button>
              <button type="button" data-bk-target="S3 对象存储" class="min-h-[34px] px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">备份至 S3</button>
              <button type="button" data-bk-target="Telegram Bot" class="min-h-[34px] px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">发送 Telegram</button>
            </div>
          ` : ''}
        </div>

        ${sub === 'export' ? `
          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4 font-mono text-xs">
            <form id="schedBackupForm" class="p-4 border space-y-2.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="font-bold text-sm" style="color: var(--hud-white);">定时自动备份 (3 步向导)</div>
              <div>
                <div class="flex items-center justify-between mb-1">
                  <label style="color: var(--hud-dim);">1. 勾选备份目标 (数据库与实例)</label>
                  <button type="button" id="bkSelectAllBtn" class="text-[10px] underline" style="color: var(--hud-teal);">全选 / 取消全选</button>
                </div>
                <div id="bkTargetsBox" class="max-h-28 overflow-y-auto p-2 border grid grid-cols-2 gap-1 text-[11px]" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
                  ${(state.databases || []).map(d => `<label class="flex items-center gap-1 truncate"><input type="checkbox" name="bkTargetItem" value="${escapeHtml(d.name || d.db)}" checked /> <span>DB: ${escapeHtml(d.name || d.db)}</span></label>`).join('')}
                  ${(state.instances || []).map(i => `<label class="flex items-center gap-1 truncate"><input type="checkbox" name="bkTargetItem" value="${escapeHtml(i.name)}" checked /> <span>实例: ${escapeHtml(i.name)}</span></label>`).join('')}
                  ${(!(state.databases || []).length && !(state.instances || []).length) ? '<span style="color:var(--hud-dim);">暂无实例或数据库 (默认 all)</span>' : ''}
                </div>
                <div class="mt-2">
                  <div class="text-[11px] mb-1" style="color: var(--hud-dim);">外部挂载卷与数据目录 (.Mounts)</div>
                  <div id="bkMountsBox" class="max-h-24 overflow-y-auto p-2 border space-y-1 text-[11px]" style="border-color: var(--hud-line); background: var(--hud-panel-2); color: var(--hud-dim);">正在探测容器挂载路径...</div>
                </div>
              </div>
              <div class="grid grid-cols-2 gap-2">
                <div><label class="block mb-1" style="color: var(--hud-dim);">2. 备份频率</label>
                  <select id="bkCronPreset" class="w-full px-2 py-1 border bg-black text-white" style="border-color: var(--hud-line);">
                    <option value="0 3 * * *">每天凌晨 3 点 (0 3 * * *)</option>
                    <option value="0 */6 * * *">每 6 小时 (0 */6 * * *)</option>
                    <option value="0 2 * * 0">每周日凌晨 2 点 (0 2 * * 0)</option>
                    <option value="custom">自定义 Cron</option>
                  </select>
                  <input id="bkCron" value="0 3 * * *" class="hidden mt-1 w-full px-2 py-1 border bg-transparent" style="border-color: var(--hud-line);" />
                </div>
                <div><label class="block mb-1" style="color: var(--hud-dim);">保留份数</label><input id="bkRetain" type="number" value="7" min="1" class="w-full px-2 py-1 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              </div>
              <div class="grid grid-cols-2 gap-2 items-center">
                <div><label class="block mb-1" style="color: var(--hud-dim);">3. 存储目的地</label>
                  <select id="bkDest" class="w-full px-2 py-1 border bg-black text-white" style="border-color: var(--hud-line);">
                    <option value="local">本地归档 (/backups)</option>
                    <option value="imgbed">CloudFlare-ImgBed (/upload)</option>
                  </select>
                </div>
                <label class="flex items-center gap-1.5 pt-4"><input id="bkIncludeOci" type="checkbox" /> <span>同时导出 OCI 镜像 (推荐 S3/R2)</span></label>
              </div>
              <div class="flex gap-2">
                <button type="submit" class="px-3 py-1.5 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">保存定时策略</button>
                <button type="button" id="bkRunNowBtn" class="px-3 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">立即执行热备</button>
              </div>
            </form>
            <div class="p-4 border space-y-2.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="font-bold text-sm" style="color: var(--hud-white);">原生配置容灾恢复</div>
              <p style="color: var(--hud-dim);">一键导出/恢复 SQLite 状态库 + 编排 Stack/模板配置（严格隔离无垣网关密钥）。</p>
              <div class="flex flex-wrap gap-2 pt-1">
                <a href="/api/v1/recovery/export" class="px-3 py-1.5 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">⬇ 导出容灾包 (.tar.gz)</a>
                <label class="cursor-pointer px-3 py-1.5 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">
                  ⬆ 上传恢复容灾包<input id="drRestoreFile" type="file" accept=".tar.gz,.tgz" class="hidden" />
                </label>
              </div>
            </div>
          </div>
          <div class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="font-bold" style="color: var(--hud-white);">快照与导出记录</div>
            ${state.backups.map(b => `
              <div class="p-2.5 border flex items-center justify-between gap-2" style="border-color: var(--hud-line);">
                <div>
                  <div style="color: var(--hud-white);">${escapeHtml(b.target)} · ${escapeHtml(b.size)}</div>
                  <div style="color: var(--hud-dim);">${escapeHtml(b.scope)} · ${escapeHtml(b.time)}</div>
                </div>
                <span class="text-emerald-400">完成</span>
              </div>
            `).join('')}
          </div>
        ` : sub === 'channels' ? `
          <div class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="flex items-center justify-between">
              <span class="font-bold" style="color: var(--hud-white);">通知渠道配置</span>
              <button type="button" id="reqBrowserNotifBtn" class="px-2.5 py-1 border border-sky-500/60 text-sky-400">开启浏览器桌面通知</button>
            </div>
            <label class="block">Webhook 地址:<input id="cfgWebhook" type="url" value="${escapeHtml(state.notifications.webhookUrl)}" class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
            <div class="grid grid-cols-2 gap-2">
              <label class="block">ntfy 服务器:<input id="cfgNtfySrv" type="url" value="${escapeHtml(state.notifications.ntfyServer)}" class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
              <label class="block">ntfy 主题:<input id="cfgNtfyTopic" type="text" value="${escapeHtml(state.notifications.ntfyTopic)}" class="mt-1 w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></label>
            </div>
            <div class="flex gap-2">
              <button type="button" id="saveNotifBtn" class="min-h-[32px] px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">保存通知配置</button>
              <button type="button" id="testNotifBtn" class="min-h-[32px] px-3 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">发送测试推送</button>
            </div>
          </div>
        ` : `
          <div class="p-4 border space-y-2 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="font-bold" style="color: var(--hud-white);">实时事件推送日志</div>
            <div class="max-h-[420px] overflow-y-auto space-y-1.5">
              ${state.eventLog.map(ev => `<div><span style="color:var(--hud-dim)">[${escapeHtml(ev.ts)}]</span> <span class="text-sky-400">[${escapeHtml(ev.level)}]</span> <span>${escapeHtml(ev.msg)}</span></div>`).join('')}
            </div>
          </div>
        `}
      `;

      const getSelectedMountPaths = () => Array.from(document.querySelectorAll('#bkMountsBox input[name="bkMountItem"]:checked')).map(el => el.value);
      if (sub === 'export') {
        apiJson('/api/v1/backup/mounts').then(r => {
          const box = document.getElementById('bkMountsBox');
          if (!box) return;
          const ms = r.mounts || [];
          box.innerHTML = ms.length ? ms.map(m => `<label class="flex items-center justify-between gap-2"><span class="flex items-center gap-1 truncate"><input type="checkbox" name="bkMountItem" value="${escapeHtml(m.source)}" checked /> <span class="truncate">${escapeHtml(m.container)}: ${escapeHtml(m.source)}</span></span><span class="shrink-0" style="color:var(--hud-teal);">${m.sizeMb} MB</span></label>`).join('') : '未发现额外宿主机挂载卷';
        });
      }

      root.querySelectorAll('[data-bk-target]').forEach(b => b.addEventListener('click', async () => {
        const tgt = b.dataset.bkTarget;
        const targetCode = tgt === 'S3 对象存储' ? 's3' : tgt === 'Telegram Bot' ? 'telegram' : 'local';
        const res = await apiJson('/api/v1/backups', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ kind: 'full', target: targetCode, paths: getSelectedMountPaths() })
        });
        if (res.ok && res.id) {
          if (targetCode === 'local') window.location.href = `/api/v1/backups/${encodeURIComponent(res.id)}/download`;
          await hydrateBackendState();
          renderBackupModule();
          showToast(res.detail || '备份已生成', 'ok');
        } else showToast(res.error || '备份失败', 'warn');
      }));

      const getSelectedBackupTargets = () => {
        const all = Array.from(document.querySelectorAll('#bkTargetsBox input[name="bkTargetItem"]'));
        const checked = all.filter(el => el.checked).map(el => el.value);
        if (!all.length || checked.length === all.length) return { targetId: 'all', targetIds: ['all'] };
        return { targetId: checked[0] || 'all', targetIds: checked };
      };
      document.getElementById('bkSelectAllBtn')?.addEventListener('click', () => {
        const boxes = Array.from(document.querySelectorAll('#bkTargetsBox input[name="bkTargetItem"]'));
        const allChecked = boxes.length && boxes.every(b => b.checked);
        boxes.forEach(b => { b.checked = !allChecked; });
      });
      document.getElementById('bkCronPreset')?.addEventListener('change', e => {
        const cronInp = document.getElementById('bkCron');
        if (!cronInp) return;
        if (e.target.value === 'custom') {
          cronInp.classList.remove('hidden');
        } else {
          cronInp.classList.add('hidden');
          cronInp.value = e.target.value;
        }
      });
      document.getElementById('schedBackupForm')?.addEventListener('submit', async e => {
        e.preventDefault();
        const tgts = getSelectedBackupTargets();
        const cronExpr = document.getElementById('bkCronPreset')?.value === 'custom'
          ? (document.getElementById('bkCron').value.trim() || '0 3 * * *')
          : (document.getElementById('bkCronPreset')?.value || '0 3 * * *');
        const res = await apiJson('/api/v1/backups/schedules', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            targetId: tgts.targetId,
            targetIds: tgts.targetIds,
            cronExpr,
            retention: Number(document.getElementById('bkRetain').value) || 7,
            destination: document.getElementById('bkDest').value,
            includeOci: document.getElementById('bkIncludeOci').checked
          })
        });
        showToast(res.ok ? '定时备份策略已保存' : (res.error || '保存失败'), res.ok ? 'ok' : 'warn');
      });
      document.getElementById('bkRunNowBtn')?.addEventListener('click', async () => {
        const tgts = getSelectedBackupTargets();
        const res = await apiJson('/api/v1/backups/run', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            targetId: tgts.targetId,
            targetIds: tgts.targetIds,
            retention: Number(document.getElementById('bkRetain')?.value) || 7,
            destination: document.getElementById('bkDest')?.value || 'local',
            includeOci: document.getElementById('bkIncludeOci')?.checked || false
          })
        });
        showToast(res.ok ? `热备完成: ${res.detail || ''}` : (res.error || '热备失败'), res.ok ? 'ok' : 'warn');
      });
      document.getElementById('drRestoreFile')?.addEventListener('change', async e => {
        const f = e.target.files?.[0];
        if (!f) return;
        const buf = await f.arrayBuffer();
        const r = await fetch('/api/v1/recovery/restore', { method: 'POST', body: buf });
        const d = await r.json().catch(() => ({ ok: false }));
        showToast(d.ok ? '容灾配置已恢复' : (d.error || '恢复失败'), d.ok ? 'ok' : 'warn');
      });

      const reqBtn = document.getElementById('reqBrowserNotifBtn');
      if (reqBtn) reqBtn.addEventListener('click', async () => {
        if (!('Notification' in window)) { showToast('当前浏览器不支持桌面通知', 'warn'); return; }
        const perm = await Notification.requestPermission();
        notifyEvent('通知', `浏览器桌面通知权限: ${perm}`, perm === 'granted' ? 'ok' : 'warn');
      });

      const saveBtn = document.getElementById('saveNotifBtn');
      if (saveBtn) saveBtn.addEventListener('click', async () => {
        state.notifications.webhookUrl = document.getElementById('cfgWebhook').value.trim();
        state.notifications.ntfyServer = document.getElementById('cfgNtfySrv').value.trim();
        state.notifications.ntfyTopic = document.getElementById('cfgNtfyTopic').value.trim();
        await apiJson('/api/v1/notifications', {
          method: 'PUT', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ ntfy_url: state.notifications.ntfyServer, ntfy_topic: state.notifications.ntfyTopic })
        });
        if (state.notifications.webhookUrl) {
          await apiJson('/api/v1/webhooks', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ url: state.notifications.webhookUrl, events: ['*'] })
          });
        }
        saveState();
        notifyEvent('通知', 'Webhook 与 ntfy 推送参数已保存至后端', 'ok');
      });

      const testBtn = document.getElementById('testNotifBtn');
      if (testBtn) testBtn.addEventListener('click', async () => {
        await apiJson('/api/v1/agents/runs', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ kind: 'notification-test' })
        });
      });
    }

