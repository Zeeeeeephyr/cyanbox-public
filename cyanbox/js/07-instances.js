    async function discoverInstancePorts(inst) {
      if (!inst) return;
      try {
        const res = await fetch('/api/v1/instances/discover-ports', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            instanceId: inst.id,
            name: inst.name,
            image: inst.image,
            kind: inst.kind,
            templatePorts: (inst.ports || []).map(p => p.port),
            runtimePorts: []
          })
        });
        const data = await res.json();
        if (data.ok && Array.isArray(data.ports)) {
          const prevMap = new Map((inst.ports || []).map(p => [Number(p.port), p]));
          inst.ports = data.ports.map(dp => {
            const old = prevMap.get(Number(dp.port));
            const rule = state.wuyuanRules.find(r => Number(r.port) === Number(dp.port) && (r.instanceId === inst.id || r.target === dp.loopback));
            return {
              port: Number(dp.port),
              proto: dp.proto || old?.proto || 'http',
              loopback: dp.loopback || old?.loopback || `127.0.0.1:${10000 + Number(dp.port)}`,
              source: dp.source || old?.source || 'OCI ExposedPorts',
              label: old?.label || dp.label || '服务',
              online: Boolean(rule || dp.online || old?.online),
              policy: rule?.policy || dp.policy || old?.policy || 'public',
              subdomain: rule?.subdomain || dp.subdomain || old?.subdomain || ''
            };
          });
          if (!inst.primaryPort && inst.ports.length) inst.primaryPort = inst.ports[0].port;
          saveState();
          if (state.currentView === 'hud' && state.hudActiveMod === 'compute') renderComputeModule();
        }
      } catch (e) {}
    }

    async function exposeInstancePort(inst, portNum) {
      if (!inst) return;
      const pObj = (inst.ports || []).find(p => Number(p.port) === Number(portNum));
      if (!pObj) return;
      try {
        const res = await fetch('/api/v1/wuyuan/expose', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            instanceId: inst.id,
            instanceName: inst.name,
            port: pObj.port,
            proto: pObj.proto || 'http',
            target: pObj.loopback || `127.0.0.1:${10000 + Number(pObj.port)}`,
            label: pObj.label || '服务',
            policy: pObj.policy || 'public',
            nodeId: inst.nodeId || ''
          })
        });
        const data = await res.json();
        if (data.ok && data.rule) {
          pObj.online = true;
          pObj.subdomain = data.rule.subdomain;
          pObj.policy = data.rule.policy;
          const idx = state.wuyuanRules.findIndex(r => r.id === data.rule.id || (Number(r.port) === Number(data.rule.port) && r.instanceId === inst.id));
          if (idx >= 0) state.wuyuanRules[idx] = data.rule;
          else state.wuyuanRules.unshift(data.rule);
          saveState();
          renderComputeModule();
          if (state.hudActiveMod === 'wuyuan') renderWuyuanModule();
          notifyEvent('无垣上线', `${data.rule.cli} -> https://${data.rule.subdomain} (${data.rule.policy === 'public' ? '公开直通' : '授权验证'})`, 'ok');
        } else showToast(data.error || '网关曝光失败', 'warn');
      } catch (e) {
        showToast('无垣守护进程连接异常', 'warn');
      }
    }

    function openAddPortModal(inst) {
      if (!inst) return;
      openModal(`添加绑定端口 · ${inst.name}`, `
        <form id="addPortForm" class="space-y-3 font-mono text-xs">
          <div>
            <label class="block text-zinc-400 mb-1">容器/微虚机内部监听端口</label>
            <input id="customPortNum" type="number" min="1" max="65535" value="9000" required class="w-full px-3 py-2 border border-zinc-700 bg-black text-white focus:outline-none" />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">协议类型</label>
              <select id="customPortProto" class="w-full px-3 py-2 border border-zinc-700 bg-black text-white">
                <option value="http">HTTP (Web 服务)</option>
                <option value="tcp">TCP (SSH / RDP / DB)</option>
              </select>
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">用途备注</label>
              <input id="customPortLabel" type="text" value="自定义服务" required class="w-full px-3 py-2 border border-zinc-700 bg-black text-white focus:outline-none" />
            </div>
          </div>
          <label class="flex items-center gap-2 text-zinc-300 pt-1">
            <input id="customPortAutoExpose" type="checkbox" checked class="accent-sky-500" />
            <span>绑定后立即通过无垣「上线」公网访问</span>
          </label>
          <div class="flex justify-end gap-2 pt-2">
            <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border border-zinc-700 text-zinc-300">取消</button>
            <button type="submit" class="px-4 py-1.5 bg-white text-black font-bold">确认绑定</button>
          </div>
        </form>
      `);
      document.getElementById('addPortForm').addEventListener('submit', async e => {
        e.preventDefault();
        const port = Number(document.getElementById('customPortNum').value);
        const proto = document.getElementById('customPortProto').value;
        const label = document.getElementById('customPortLabel').value.trim() || '自定义';
        const autoExpose = document.getElementById('customPortAutoExpose').checked;
        if (!port || port < 1 || port > 65535) return;
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/ports`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ port, proto, label })
        });
        document.getElementById('modalCloseBtn').click();
        if (res.ok && res.port) {
          await refreshInstances();
          const refreshed = state.instances.find(x => x.id === inst.id) || inst;
          renderComputeModule();
          notifyEvent('端口绑定', `已绑定 ${inst.name}:${port} -> ${res.port.loopback}`, 'ok');
          if (autoExpose) await exposeInstancePort(refreshed, res.port.port);
        } else showToast(res.error || '绑定端口失败', 'warn');
      });
    }

    async function mountInstanceNoVnc(inst) {
      const mount = document.getElementById('novncMount');
      const statusEl = document.getElementById('novncStatus');
      if (!mount) return;
      disposeActiveInstanceSessions();
      if (statusEl) statusEl.textContent = '正在加载 @novnc/novnc...';
      try {
        const mod = await import('https://cdn.jsdelivr.net/npm/@novnc/novnc@1.7.0/+esm');
        const RFB = mod.default || mod.RFB;
        if (!document.getElementById('novncMount')) return;
        const wsProto = location.protocol === 'https:' ? 'wss://' : 'ws://';
        const nq = inst.remote && inst.nodeId ? `?nodeId=${encodeURIComponent(inst.nodeId)}` : '';
        const wsUrl = `${wsProto}${location.host}/api/v1/instances/${encodeURIComponent(inst.name)}/vnc/ws${nq}`;
        const rfb = new RFB(mount, wsUrl);
        rfb.scaleViewport = true;
        rfb.resizeSession = true;
        rfb.viewOnly = false;
        activeNoVncRfb = rfb;

        rfb.addEventListener('connect', () => {
          if (statusEl) statusEl.textContent = `已连接 (${inst.name}) · RFB 3.8`;
        });
        rfb.addEventListener('disconnect', e => {
          if (statusEl) statusEl.textContent = e?.detail?.clean ? '已断开连接' : '连接中断，可点击重连';
        });
        rfb.addEventListener('clipboard', e => {
          if (e?.detail?.text && navigator.clipboard?.writeText) {
            navigator.clipboard.writeText(e.detail.text).catch(() => {});
          }
        });
      } catch (err) {
        if (statusEl) statusEl.textContent = 'noVNC 加载失败';
        mount.innerHTML = `<div class="p-6 font-mono text-xs text-red-400">无法连接 noVNC：${escapeHtml(err?.message || '请检查网络或 WS 通道')}</div>`;
      }
    }

    async function mountInstanceTtyZmodem(inst) {
      const mount = document.getElementById('instSshMount');
      const statusEl = document.getElementById('instSshStatus');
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
        rows: 22,
        cols: 92
      });
      term.open(mount);
      activeTtyTerm = term;

      const wsProto = location.protocol === 'https:' ? 'wss://' : 'ws://';
      const nq = inst.remote && inst.nodeId ? `?nodeId=${encodeURIComponent(inst.nodeId)}` : '';
      const wsUrl = `${wsProto}${location.host}/api/v1/instances/${encodeURIComponent(inst.name)}/tty/ws${nq}`;
      const ws = new WebSocket(wsUrl);
      ws.binaryType = 'arraybuffer';
      activeTtyWs = ws;

      const zsentry = window.Zmodem ? new window.Zmodem.Sentry({
        to_terminal: octets => {
          try { term.write(new Uint8Array(octets)); } catch (e) {}
        },
        sender: octets => {
          if (ws.readyState === WebSocket.OPEN) ws.send(new Uint8Array(octets));
        },
        on_retract: () => {},
        on_detect: detection => {
          const zsession = detection.confirm();
          if (zsession.type === 'receive') {
            zsession.on('offer', xfer => {
              const chunks = [];
              xfer.on('input', payload => chunks.push(new Uint8Array(payload)));
              xfer.accept().then(() => {
                const det = xfer.get_details();
                const blob = new Blob(chunks);
                const a = document.createElement('a');
                a.href = URL.createObjectURL(blob);
                a.download = det.name || 'download.bin';
                a.click();
                notifyEvent('ZMODEM', `已通过 sz 接收文件 ${det.name}`, 'ok');
              }).catch(() => {});
            });
            zsession.start();
          } else {
            zsession.abort();
          }
        }
      }) : null;

      ws.addEventListener('open', () => {
        if (statusEl) statusEl.textContent = `ttyd + ZMODEM 已连接 (${inst.name})`;
      });
      ws.addEventListener('message', ev => {
        if (typeof ev.data === 'string') {
          term.write(ev.data);
        } else if (zsentry) {
          zsentry.consume(ev.data);
        } else {
          term.write(new Uint8Array(ev.data));
        }
      });
      ws.addEventListener('close', () => {
        if (statusEl) statusEl.textContent = '终端已断开';
      });
      term.onData(data => {
        if (ws.readyState === WebSocket.OPEN) ws.send(data);
      });
    }

    async function uploadFileToInstanceScope(inst, file) {
      if (!inst || !file) return;
      try {
        const res = await fetch(`/_files/inst-${encodeURIComponent(inst.name)}/api/upload?name=${encodeURIComponent(file.name)}`, {
          method: 'POST',
          body: file
        });
        const data = await res.json();
        if (data.ok) {
          notifyEvent('文件直传', `已上传 ${file.name} 至 ${inst.name} 工作目录`, 'ok');
          if (activeTtyWs && activeTtyWs.readyState === WebSocket.OPEN) {
            activeTtyWs.send(`ls\r`);
          }
        } else {
          showToast(data.error || '上传失败', 'warn');
        }
      } catch (e) {
        showToast('上传通道异常', 'warn');
      }
    }

    function renderComputeModule(targetRootEl, overrideMode) {
      const root = targetRootEl || document.getElementById('hud-mod-compute');
      disposeActiveInstanceSessions();
      const activeMode = overrideMode || state.computeLeftMode || 'instance';

      if (activeMode === 'runtimes') {
        const langs = [
          { id: 'php', name: 'PHP', ver: '8.3 / 8.2', ext: ['pdo_mysql', 'redis', 'gd', 'opcache'] },
          { id: 'java', name: 'Java', ver: '21 / 17', ext: ['maven', 'gradle', 'spring-boot'] },
          { id: 'node', name: 'Node.js', ver: '22 / 20', ext: ['pnpm', 'pm2', 'typescript'] },
          { id: 'go', name: 'Go', ver: '1.24 / 1.23', ext: ['golangci-lint', 'air', 'delve'] },
          { id: 'python', name: 'Python', ver: '3.13 / 3.12', ext: ['uv', 'poetry', 'uvicorn'] },
          { id: 'dotnet', name: '.NET', ver: '9.0 / 8.0', ext: ['efcore', 'aspire'] }
        ];
        window.__rtActiveLang = window.__rtActiveLang || 'php';
        const cur = langs.find(l => l.id === window.__rtActiveLang) || langs[0];
        root.innerHTML = `
          <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
            <div>
              <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">运行环境 (PHP / Java / Node.js / Go / Python / .NET)</h2>
              <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">多语言运行时隔离创建 · 扩展模板预装 · 构建缓存一键清理</p>
            </div>
            <button type="button" id="rtCleanCacheBtn" class="min-h-[34px] px-3 py-1 border font-mono text-xs" style="border-color: var(--hud-line-strong); color: var(--hud-white);">清理构建缓存</button>
          </div>
          <div class="flex flex-wrap gap-1 border-b pb-2" style="border-color: var(--hud-line);">
            ${langs.map(l => `
              <button type="button" data-rt-lang="${l.id}" class="min-h-[32px] px-3 py-1 border font-mono text-xs"
                style="border-color:${cur.id === l.id ? 'var(--hud-white)' : 'var(--hud-line)'};background:${cur.id === l.id ? 'var(--hud-white)' : 'transparent'};color:${cur.id === l.id ? 'var(--hud-bg)' : 'var(--hud-dim)'};">
                ${l.name}
              </button>
            `).join('')}
          </div>
          <form id="rtCreateForm" class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="font-bold text-sm" style="color: var(--hud-white);">创建 ${cur.name} 运行环境 (${cur.ver})</div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
              <input id="rtInstName" type="text" value="rt-${cur.id}-${Date.now().toString(36).slice(-4)}" required class="px-3 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
              <div class="flex flex-wrap items-center gap-2">
                ${cur.ext.map(ex => `<label class="inline-flex items-center gap-1"><input type="checkbox" name="rtExt" value="${ex}" checked /><span>${ex}</span></label>`).join('')}
              </div>
            </div>
            <button type="submit" class="min-h-[34px] px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">创建运行时</button>
          </form>
        `;
        root.querySelectorAll('[data-rt-lang]').forEach(b => b.addEventListener('click', () => {
          window.__rtActiveLang = b.dataset.rtLang;
          renderComputeModule();
        }));
        document.getElementById('rtCleanCacheBtn')?.addEventListener('click', async () => {
          const res = await window.runAsyncTask({ title: '清理运行时构建缓存', url: '/api/v1/runtimes/clean-cache', method: 'POST', body: {} });
          if (res.ok) showToast(res.message || '缓存已清理', 'ok');
        });
        document.getElementById('rtCreateForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const name = document.getElementById('rtInstName').value.trim();
          const exts = [...root.querySelectorAll('input[name=rtExt]:checked')].map(c => c.value);
          const res = await window.runAsyncTask({
            title: `创建 ${cur.name} 运行环境 · ${name}`,
            url: '/api/v1/runtimes',
            method: 'POST',
            body: { lang: cur.id, name, extensions: exts }
          });
          if (res.ok) { await refreshInstances(); renderHudSecondaryCol('compute'); }
        });
        return;
      }

      if (state.computeLeftMode === 'compose') {
        root.innerHTML = `
          <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
            <div>
              <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">Docker Compose 编排栈</h2>
              <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">声明式容器组调度与端口自动映射</p>
            </div>
            <button type="button" id="deployComposeBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">解析并拉起编排栈</button>
          </div>
          <textarea id="composeYamlEditor" rows="14" class="w-full p-3 border font-mono text-xs bg-transparent focus:outline-none" style="border-color: var(--hud-line); color: var(--hud-white);">${escapeHtml(state.files.find(f => f.path.endsWith('compose.yaml'))?.content || '')}</textarea>
        `;
        document.getElementById('deployComposeBtn').addEventListener('click', async () => {
          const yaml = document.getElementById('composeYamlEditor').value;
          const res = await window.runAsyncTask({
            title: '部署 Compose 编排栈',
            url: '/api/v1/stacks',
            method: 'POST',
            body: { name: 'cyanbox-compose', composeYaml: yaml }
          });
          await refreshInstances();
          if (res.ok) notifyEvent('编排', 'Compose 编排栈已提交并触发部署', 'ok');
          else showToast(res.error || 'Compose 部署失败', 'warn');
        });
        return;
      }

      if (activeMode === 'images') {
        root.innerHTML = `
          <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">OCI 本地镜像仓库 (${state.ociImages.length})</h2>
            <div class="flex items-center gap-2 font-mono text-xs">
              <button type="button" id="imgPullBtn" class="px-3 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 拉取镜像</button>
              <button type="button" id="imgPruneBtn" class="px-3 py-1.5 border border-amber-500/60 text-amber-400">清理悬空镜像 (Prune)</button>
              <button type="button" id="dockerPruneAllBtn" class="px-3 py-1.5 border border-sky-500/60 text-sky-400">清理未使用网络与镜像</button>
            </div>
          </div>
          <div class="border overflow-x-auto" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <table class="w-full text-left font-mono text-xs">
              <thead><tr class="border-b" style="border-color: var(--hud-line); color: var(--hud-dim);"><th class="p-3">OCI 镜像仓库</th><th class="p-3">标签</th><th class="p-3">体积</th><th class="p-3">来源</th><th class="p-3 text-right">操作</th></tr></thead>
              <tbody class="divide-y" style="border-color: var(--hud-line);">
                ${state.ociImages.map(im => {
                  const fullRef = `${im.repo}:${im.tag}`;
                  return `<tr><td class="p-3 font-bold" style="color:var(--hud-white);">${escapeHtml(im.repo)}</td><td class="p-3">${escapeHtml(im.tag)}</td><td class="p-3 tabular-nums">${escapeHtml(im.size)}</td><td class="p-3">${escapeHtml(im.source)}</td><td class="p-3 text-right"><button type="button" data-del-img="${escapeHtml(fullRef)}" class="px-2 py-0.5 border border-rose-500/50 text-rose-400">删除</button></td></tr>`;
                }).join('')}
              </tbody>
            </table>
          </div>
        `;
        document.getElementById('imgPullBtn')?.addEventListener('click', async () => {
          const ref = prompt('输入要拉取的镜像名称（如 hello-world 或 nginx:alpine）');
          if (!ref) return;
          const res = await window.runAsyncTask({ title: `拉取镜像 · ${ref}`, url: '/api/v1/images', method: 'POST', body: { ref } });
          if (res.ok) {
            const imRes = await apiJson('/api/v1/images');
            if (imRes.ok && Array.isArray(imRes.images)) state.ociImages = imRes.images;
            await hydrateBackendState();
            renderComputeModule(root, activeMode);
          }
        });
        document.getElementById('imgPruneBtn')?.addEventListener('click', async () => {
          const res = await window.runAsyncTask({ title: '清理悬空 OCI 镜像', url: '/api/v1/images/prune', method: 'POST', body: {} });
          if (res.ok) { await hydrateBackendState(); renderComputeModule(root, activeMode); }
        });
        document.getElementById('dockerPruneAllBtn')?.addEventListener('click', async () => {
          const res = await apiJson('/api/v1/system/docker-prune', { method: 'POST' });
          if (res.ok) {
            showToast('已清理未使用 Docker 网络与悬空镜像', 'ok');
            await hydrateBackendState();
            renderComputeModule(root, activeMode);
          } else showToast(res.error || '清理失败', 'warn');
        });
        root.querySelectorAll('[data-del-img]').forEach(b => b.addEventListener('click', async () => {
          const r = b.dataset.delImg;
          const res = await apiJson(`/api/v1/images?ref=${encodeURIComponent(r)}`, { method: 'DELETE' });
          if (res.ok) { showToast('已删除镜像 ' + r, 'ok'); await hydrateBackendState(); renderComputeModule(root, activeMode); }
          else showToast(res.error || '删除镜像失败', 'warn');
        }));
        return;
      }

      if (activeMode === 'volumes') {
        root.innerHTML = `
          <div class="pb-3 border-b" style="border-color: var(--hud-line);">
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">持久化存储卷 & Docker 引擎</h2>
            <button type="button" id="createVolumeBtn" class="mt-2 px-3 py-1 border">创建存储卷</button>
          </div>
          <div class="p-4 border font-mono text-xs space-y-3" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-bold text-sm" style="color: var(--hud-white);">Docker 引擎存储目录 (data-root) & 国内镜像加速</span>
              <button type="button" id="dockerMirrorSpeedBtn" class="px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">⚡ 一键测速</button>
            </div>
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">Docker 数据目录 (/etc/docker/daemon.json data-root，如 /mnt/data/docker)</label>
              <input id="dockerDataRootInp" value="/var/lib/docker" class="w-full px-3 py-1.5 border bg-transparent" style="border-color: var(--hud-line-strong); color: var(--hud-white);" />
            </div>
            <div id="dockerMirrorsBox" class="grid grid-cols-1 md:grid-cols-2 gap-2">
              ${['https://docker.1ms.run', 'https://docker.xuanyuan.me', 'https://docker.m.daocloud.io', 'https://docker-0.unsee.tech'].map(u => `
                <label class="p-2 border flex items-center justify-between gap-2" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
                  <span class="flex items-center gap-2 truncate"><input type="checkbox" name="dkMirrorChk" value="${u}" checked /> <span class="truncate">${u}</span></span>
                  <span class="dk-ms text-[10px]" data-ms-url="${u}" style="color: var(--hud-dim);">未测速</span>
                </label>
              `).join('')}
            </div>
            <button type="button" id="saveDockerDaemonBtn" class="px-3 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存并重启 Docker</button>
          </div>
          <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            ${state.ociVolumes.map(v => `
              <div class="p-4 border font-mono text-xs space-y-1.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(v.name)}</div>
                <div style="color: var(--hud-dim);">驱动: ${escapeHtml(v.driver)} · 挂载: ${escapeHtml(v.mount)}</div>
                <div class="tabular-nums text-emerald-400">已用 ${escapeHtml(v.used)} / 配额 ${escapeHtml(v.quota)}</div>
              </div>
            `).join('')}
          </div>
        `;
        apiJson('/api/v1/docker/daemon-config').then(cfg => {
          if (cfg.ok) {
            const inp = document.getElementById('dockerDataRootInp');
            if (inp && cfg.dataRoot) inp.value = cfg.dataRoot;
          }
        });
        document.getElementById('dockerMirrorSpeedBtn')?.addEventListener('click', async () => {
          showToast('正在并发测速 4 个国内镜像源...', 'info');
          const r = await apiJson('/api/v1/docker/mirror-speedtest', { method: 'POST' });
          if (r.ok && Array.isArray(r.results)) {
            r.results.forEach(item => {
              const el = document.querySelector(`[data-ms-url="${item.url}"]`);
              if (el) {
                el.textContent = item.ok ? `${item.latencyMs} ms` : '超时';
                el.style.color = item.ok ? '#34d399' : '#f87171';
              }
            });
          }
        });
        document.getElementById('saveDockerDaemonBtn')?.addEventListener('click', async () => {
          const dataRoot = document.getElementById('dockerDataRootInp')?.value.trim();
          const registryMirrors = Array.from(document.querySelectorAll('input[name="dkMirrorChk"]:checked')).map(c => c.value);
          const r = await apiJson('/api/v1/docker/daemon-config', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ dataRoot, registryMirrors })
          });
          showToast(r.message || r.error || '操作完成', r.ok ? 'ok' : 'warn');
        });
        document.getElementById('createVolumeBtn').addEventListener('click', async () => {
          const name = prompt('存储卷名称');
          if (!name) return;
          const mount = prompt('创建实例时的容器挂载路径', '/data');
          if (!mount) return;
          const result = await apiJson('/api/v1/volumes', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, mount }) });
          if (!result.ok) { showToast(result.error || '创建存储卷失败', 'warn'); return; }
          const list = await apiJson('/api/v1/volumes');
          if (list.ok) state.ociVolumes = list.volumes;
          renderComputeModule(root, activeMode);
        });
        return;
      }

      if (activeMode === 'networks') {
        const nets = Array.isArray(state.dockerNetworks) ? state.dockerNetworks : [];
        root.innerHTML = `
          <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
            <div>
              <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">网络管理 (Docker / MicroVM 桥接网络)</h2>
              <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">查看、新建（支持自定义子网与网关）及清理隔离网桥</p>
            </div>
            <button type="button" id="netRefreshBtn" class="min-h-[32px] px-3 py-1 border font-mono text-xs" style="border-color: var(--hud-line-strong); color: var(--hud-white);">刷新列表</button>
          </div>
          <form id="netCreateForm" class="p-4 border grid grid-cols-1 md:grid-cols-12 gap-2 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <input id="netName" type="text" placeholder="网络名称如 cyanbox-net" required class="md:col-span-3 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
            <select id="netDriver" class="md:col-span-2 px-2 py-2 border bg-black text-white" style="border-color: var(--hud-line);">
              <option value="bridge">bridge</option>
              <option value="macvlan">macvlan</option>
            </select>
            <input id="netSubnet" type="text" placeholder="子网 (可选) 如 172.28.0.0/16" class="md:col-span-3 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
            <input id="netGateway" type="text" placeholder="网关 (可选) 如 172.28.0.1" class="md:col-span-2 px-2.5 py-2 border bg-transparent" style="border-color: var(--hud-line);" />
            <button type="submit" class="md:col-span-2 min-h-[36px] font-bold" style="background: var(--hud-white); color: var(--hud-bg);">新建网络</button>
          </form>
          <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            ${nets.map(n => `
              <div class="p-4 border font-mono text-xs space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div class="flex items-center justify-between gap-2">
                  <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(n.name)}</span>
                  <span class="px-1.5 py-0.5 border text-[10px]" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(n.driver || 'bridge')} · ${escapeHtml(n.scope || 'local')}</span>
                </div>
                <div style="color: var(--hud-dim);">子网: ${escapeHtml(n.subnet || '自动分配')} · 网关: ${escapeHtml(n.gateway || '-')}</div>
                <div class="truncate" style="color: var(--hud-text);">挂载容器 (${(n.containers || []).length}): ${escapeHtml((n.containers || []).join(', ') || '无')}</div>
                ${n.builtin ? '<div class="text-[10px] opacity-60">系统内置网络</div>' : `<div class="pt-1 flex justify-end"><button type="button" data-del-net="${escapeHtml(n.name)}" class="px-2.5 py-1 border border-rose-500/50 text-rose-400">删除网络</button></div>`}
              </div>
            `).join('')}
          </div>
        `;
        const reloadNets = async () => {
          const r = await apiJson('/api/v1/networks');
          if (r.ok) state.dockerNetworks = r.networks || [];
          renderComputeModule();
        };
        if (!nets.length) reloadNets();
        document.getElementById('netRefreshBtn')?.addEventListener('click', reloadNets);
        document.getElementById('netCreateForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const payload = {
            name: document.getElementById('netName').value.trim(),
            driver: document.getElementById('netDriver').value,
            subnet: document.getElementById('netSubnet').value.trim() || null,
            gateway: document.getElementById('netGateway').value.trim() || null
          };
          const res = await apiJson('/api/v1/networks', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(payload)
          });
          if (res.ok) {
            showToast(`已创建网络 ${payload.name}`, 'ok');
            await reloadNets();
          } else {
            showToast(res.error || '创建网络失败', 'warn');
          }
        });
        root.querySelectorAll('[data-del-net]').forEach(b => b.addEventListener('click', async () => {
          const nm = b.dataset.delNet;
          const res = await apiJson(`/api/v1/networks/${encodeURIComponent(nm)}`, { method: 'DELETE' });
          if (res.ok) {
            showToast(`已删除网络 ${nm}`, 'ok');
            await reloadNets();
          } else {
            showToast(res.error || '删除网络失败', 'warn');
          }
        }));
        return;
      }

      const inst = state.instances.find(i => i.id === state.selectedInstanceId) || state.instances[0];
      if (!inst) {
        root.innerHTML = '<div class="font-mono text-xs p-6" style="color:var(--hud-dim)">暂无实例，请点击左侧「+ 新建」创建。</div>';
        return;
      }
      state.selectedInstanceId = inst.id;
      const isBin = inst.kind === 'binary';
      const tab = (isBin && (state.instanceTab === 'vnc' || state.instanceTab === 'snapshots')) ? 'overview' : (state.instanceTab || 'overview');
      const instTabs = [
        ['overview', '概览'],
        ...(isBin ? [] : [['vnc', 'VNC 桌面']]),
        ['ssh', 'SSH / 终端'],
        ['files', '双向文件'],
        ['ports', '端口'],
        ...(isBin ? [] : [['snapshots', '快照']])
      ];

      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <div class="flex items-center gap-2.5">
              <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">${escapeHtml(inst.name)}</h2>
              <span class="px-1.5 py-0.5 font-mono text-[10px] border ${inst.status === 'running' ? 'border-emerald-500/60 text-emerald-400' : 'border-zinc-600 text-zinc-400'}">${inst.status === 'running' ? '运行中' : '已停止'}</span>
              <span class="px-1.5 py-0.5 font-mono text-[10px] border" style="border-color: var(--hud-line); color: var(--hud-teal);">${inst.kind === 'microvm' ? '微虚机' : inst.kind === 'binary' ? '单二进制' : '容器'}</span>
              ${inst.remote ? `<span class="px-1.5 py-0.5 font-mono text-[10px] border border-sky-500/60 text-sky-400">远端节点: ${escapeHtml(inst.nodeName || inst.nodeId)}</span>` : ''}
            </div>
            <p class="font-mono text-xs mt-0.5 tabular-nums" style="color: var(--hud-dim);">
              ${escapeHtml(inst.image)} · ${inst.vcpu}核 / ${inst.ramGiB}G / ${inst.cowGiB}G · ${escapeHtml(inst.ip)}
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-1.5 font-mono text-xs">
            <button type="button" id="instTogglePowerBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">${inst.status === 'running' ? '停止' : '启动'}</button>
            <button type="button" id="instPauseResumeBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">${inst.status === 'paused' ? '恢复' : '暂停'}</button>
            <button type="button" id="instRestartBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">重启</button>
            <button type="button" id="instRenameBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">重命名/备注</button>
            <button type="button" id="instEditResBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">编辑配置</button>
            ${isBin ? '' : `<button type="button" id="instEditComposeBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">编辑编排</button>`}
            ${isBin ? '' : `<button type="button" id="instQuickSnapBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">Snapshot</button>`}
            <button type="button" id="instAiRemoteBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">AI 远程接入</button>
            <button type="button" id="instCloneNodesBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">复制/克隆到节点</button>
            <button type="button" id="instScaleZeroBtn" class="min-h-[32px] px-2.5 py-1 border ${inst.scaleToZero ? 'border-emerald-500/60 text-emerald-400' : ''}" style="${inst.scaleToZero ? '' : 'border-color: var(--hud-line);'}">${inst.scaleToZero ? '休眠: 已开启' : '休眠: 已关闭'}</button>
            ${isBin ? '' : `<button type="button" id="instExportOciBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">导出 OCI TAR</button>`}
            <button type="button" id="instDiscoverBtn" class="min-h-[32px] px-2.5 py-1 border" style="border-color: var(--hud-line);">探测端口</button>
            <button type="button" id="instDeleteBtn" class="min-h-[32px] px-2.5 py-1 border border-red-500/50 text-red-400">删除</button>
          </div>
        </div>

        <!-- Horizontal Top Tabs inside Instance Workspace -->
        <div class="flex flex-wrap items-center gap-1 border-b pb-2" style="border-color: var(--hud-line);">
          ${instTabs.map(([id, label]) => `
            <button type="button" data-inst-tab="${id}" class="min-h-[34px] px-3.5 py-1 border font-mono text-xs transition-colors"
              style="border-color:${tab === id ? 'var(--hud-white)' : 'var(--hud-line)'};background:${tab === id ? 'var(--hud-white)' : 'transparent'};color:${tab === id ? 'var(--hud-bg)' : 'var(--hud-dim)'};font-weight:${tab === id ? '700' : '500'};">
              ${label}
            </button>
          `).join('')}
        </div>

        ${tab === 'overview' ? `
          <div class="grid grid-cols-1 md:grid-cols-3 gap-4 font-mono text-xs">
            <div class="p-4 border space-y-2 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div style="color: var(--hud-dim);">实时资源用量 (CPU / RAM / 磁盘)</div>
              <div id="instStatsVal" class="text-sm font-bold tabular-nums" style="color: var(--hud-white);">${safeNum(inst.vcpu,2)}核 / ${safeNum(inst.ramGiB,2)}G / ${safeNum(inst.cowGiB,8)}G</div>
              <div id="instStatsSub" style="color: var(--hud-teal);">正在读取实时指标...</div>
            </div>
            <div class="p-4 border space-y-2 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div style="color: var(--hud-dim);">网络与主入口</div>
              <div class="text-base font-bold tabular-nums" style="color: var(--hud-white);">${escapeHtml(inst.ip || '127.0.0.1')}:${safeNum(inst.primaryPort, 0)}</div>
              <div style="color: var(--hud-dim);">在线端口 ${(inst.ports || []).filter(p => p.online).length} / ${(inst.ports || []).length}</div>
            </div>
            <div class="p-4 border space-y-2 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex items-center justify-between">
                <span style="color: var(--hud-dim);">快捷工作区 &amp; Markdown 备注</span>
                <button type="button" id="instNotesEditBtn" class="text-[10px] underline" style="color: var(--hud-teal);">编辑备注</button>
              </div>
              <div class="text-[11px] max-h-24 overflow-y-auto space-y-1 leading-relaxed" style="color: var(--hud-text);">${inst.notes ? escapeHtml(inst.notes).replace(/^### (.*)$/gm, '<div class="font-bold text-white">$1</div>').replace(/^## (.*)$/gm, '<div class="font-bold text-sky-300">$1</div>').replace(/^# (.*)$/gm, '<div class="font-bold text-emerald-300">$1</div>').replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>').replace(/`([^`]+)`/g, '<code class="px-1 bg-zinc-800">$1</code>').replace(/^- (.*)$/gm, '• $1').replace(/\n/g, '<br/>') : '<span style="color:var(--hud-dim);">无自定义备注（支持 Markdown）</span>'}</div>
              <div class="flex flex-wrap gap-2 pt-1">
                ${isBin ? '' : `<button type="button" data-jump-itab="vnc" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">VNC 桌面</button>`}
                <button type="button" data-jump-itab="ssh" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">SSH 终端</button>
                <button type="button" data-jump-itab="files" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">双向文件</button>
              </div>
            </div>
          </div>
          <div class="border flex flex-col font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="px-3 py-2 border-b flex items-center justify-between" style="border-color: var(--hud-line);">
              <span class="font-bold" style="color: var(--hud-white);">实例实时日志流 (${escapeHtml(inst.name)})</span>
              <button type="button" id="instLogsRefreshBtn" class="px-2.5 py-1 border text-[11px]" style="border-color: var(--hud-line-strong);">刷新日志</button>
            </div>
            <pre id="instLogsPre" class="p-3 h-56 overflow-y-auto text-[11px] leading-relaxed whitespace-pre-wrap" style="background: var(--hud-bg); color: var(--hud-text);">加载中...</pre>
          </div>
        ` : tab === 'vnc' ? `
          ${(String(inst.image || '').includes('redroid') || inst.templateId === 'redroid') ? `
          <div class="border flex flex-col" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="px-3 py-2 border-b flex items-center justify-between font-mono text-xs" style="border-color: var(--hud-line);">
              <span class="font-bold" style="color: var(--hud-white);">ws-scrcpy 安卓触控投屏 (ADB 5555)</span>
              <span style="color: var(--hud-teal);">${escapeHtml(inst.ip || '127.0.0.1')}:5555</span>
            </div>
            <iframe src="/_scrcpy/${encodeURIComponent(inst.name)}/" title="ws-scrcpy (${escapeHtml(inst.name)})" class="w-full h-[600px] border-0 bg-black" allowfullscreen></iframe>
          </div>
          ` : (() => {
            const portsList = Array.isArray(inst.ports) ? inst.ports : [];
            const preferredOrder = [6080, 6901, 5900, 80, 8080];
            let vncPortObj = null;
            for (const cp of preferredOrder) {
              vncPortObj = portsList.find(p => Number(p.containerPort || p.port) === cp && Number(p.hostPort || p.port) > 0);
              if (vncPortObj) break;
            }
            if (!vncPortObj) {
              vncPortObj = portsList.find(p => Number(p.containerPort || p.port) !== 22 && Number(p.hostPort || p.port) > 0);
            }
            const resolvedHostPort = vncPortObj && Number(vncPortObj.hostPort || vncPortObj.port);
            let targetHost = location.hostname;
            if (inst.remote && inst.nodeId) {
              const rn = (state.clusterNodes || []).find(n => n.id === inst.nodeId);
              if (rn && rn.endpointUrl) {
                try { targetHost = new URL(rn.endpointUrl).hostname || targetHost; } catch (_) {}
              }
            }
            const isXpAudio = /xfce|xp/i.test(`${inst.name || ''} ${inst.image || ''} ${inst.templateId || ''}`);
            if (!resolvedHostPort) {
              return `<div class="relative w-full h-[640px] bg-black flex items-center justify-center font-mono text-xs text-zinc-400">未检测到已映射的 VNC / Web 端口，请先在「端口与暴露」中探测或绑定端口</div>`;
            }
            const iframeSrc = `${location.protocol}//${targetHost}:${resolvedHostPort}/`;
            return `
              <div class="relative w-full h-[640px] bg-black">
                ${isXpAudio ? `<audio id="xpStartupAudio" src="/assets/xp-startup.mp3" autoplay preload="auto"></audio>
                <button type="button" id="xpStopMusicBtn" class="absolute top-3 right-3 z-50 px-2.5 py-1 bg-black/80 border border-zinc-600 text-white font-mono text-[11px] hover:bg-zinc-900" onclick="const a=document.getElementById('xpStartupAudio');if(a){a.pause();a.currentTime=0;}this.style.display='none';">关闭音乐</button>` : ''}
                <iframe src="${escapeHtml(iframeSrc)}" title="noVNC (${escapeHtml(inst.name)})" class="w-full h-full border-0 bg-black" allowfullscreen></iframe>
              </div>
            `;
          })()}
        ` : tab === 'ssh' ? `
          <div id="instSshDropZone" class="border flex flex-col" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="px-3 py-2 border-b flex flex-wrap items-center justify-between gap-2 font-mono text-xs" style="border-color: var(--hud-line);">
              <div class="flex items-center gap-2">
                <span class="font-bold" style="color: var(--hud-white);">ttyd + xterm.js + ZMODEM</span>
                <span id="instSshStatus" style="color: var(--hud-teal);">连接中...</span>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <label class="cursor-pointer px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">
                  上传文件到工作目录<input id="instSshUploadInput" type="file" class="hidden" />
                </label>
                <button type="button" id="sshTestSzBtn" class="px-2.5 py-1 border" style="border-color: var(--hud-line);">sz README.txt 下载</button>
                <button type="button" id="sshReconnectBtn" class="px-2.5 py-1 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">重连</button>
              </div>
            </div>
            <div class="px-3 py-1.5 border-b font-mono text-[11px]" style="border-color: var(--hud-line); color: var(--hud-dim);">
              支持拖放文件到此窗口直接上传；终端内输入 <code class="text-sky-400">sz &lt;文件名&gt;</code> 触发 ZMODEM 浏览器下载
            </div>
            <div id="instSshMount" class="w-full h-[480px] bg-black p-2"></div>
          </div>
        ` : tab === 'files' ? `
          <div id="instanceFileManager"></div>
        ` : tab === 'ports' ? `
          <div class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-bold" style="color: var(--hud-white);">主动发现端口与无垣一键上线</span>
              <button type="button" data-add-port="${inst.id}" class="px-3 py-1.5 border border-dashed font-bold" style="border-color: var(--hud-line-strong); color: var(--hud-white);">+ 添加端口</button>
            </div>
            <div class="space-y-2">
              ${(inst.ports || []).map(p => {
                const loopback = p.loopback || `127.0.0.1:${10000 + p.port}`;
                const hostPort = loopback.includes(':') ? loopback.split(':').pop() : loopback;
                let remoteIp = '';
                if (inst.remote && inst.nodeId) {
                  const rn = (state.clusterNodes || []).find(n => n.id === inst.nodeId);
                  if (rn && rn.endpointUrl) {
                    try { remoteIp = new URL(rn.endpointUrl).hostname; } catch (_) {}
                  }
                }
                const targetHost = remoteIp || location.hostname;
                const openHref = p.online && p.subdomain ? `https://${p.subdomain}` : (String(p.proto || 'http').toLowerCase().includes('http') || remoteIp ? `${location.protocol}//${targetHost}:${hostPort}` : '');
                const sshTunnelCmd = remoteIp ? `ssh -N -L ${hostPort}:127.0.0.1:${hostPort} root@${remoteIp}` : '';
                return `
                <div class="p-3 border flex flex-wrap items-center justify-between gap-3" style="border-color:${p.online ? 'rgba(16,185,129,0.55)' : 'var(--hud-line)'};background:var(--hud-panel-2);">
                  <div class="flex flex-wrap items-center gap-2.5">
                    <span class="text-sm font-bold tabular-nums" style="color:var(--hud-white);">${escapeHtml(remoteIp ? `${remoteIp}:${hostPort}` : loopback)} -&gt; ${p.port}/${escapeHtml((p.proto || 'tcp').toLowerCase() === 'http' ? 'tcp' : (p.proto || 'tcp'))}</span>
                    <span class="uppercase px-1.5 py-0.5 border text-[10px]" style="border-color: var(--hud-line); color: var(--hud-dim);">${escapeHtml(p.proto || 'http')}</span>
                    <span style="color:var(--hud-teal);">${escapeHtml(p.label || '服务')}</span>
                    ${p.online && p.subdomain ? `<span class="text-sky-400">${escapeHtml(p.subdomain)}</span>` : ''}
                  </div>
                  <div class="flex items-center gap-2">
                    ${sshTunnelCmd ? `<button type="button" onclick="copyText('${escapeHtml(sshTunnelCmd)}','SSH 隧道命令')" class="px-2 py-1 border text-[10px]" style="border-color: var(--hud-line); color: var(--hud-dim);">复制 SSH 隧道</button>` : ''}
                    ${openHref ? `<a href="${escapeHtml(openHref)}" target="_blank" rel="noopener" class="px-2.5 py-1 border font-bold" style="border-color: var(--hud-teal); color: var(--hud-teal);">打开</a>` : ''}
                    ${p.online ? `
                      <button type="button" onclick="openHudModule('wuyuan')" class="px-2.5 py-1 bg-emerald-500/15 border border-emerald-500/60 text-emerald-400 font-bold">
                        已上线 · ${escapeHtml(p.policy === 'public' ? '公开' : '授权')}
                      </button>
                    ` : `
                      <button type="button" data-expose-port="${inst.id}:${p.port}" class="px-3 py-1 bg-sky-500 text-black font-bold hover:bg-sky-400">
                        上线
                      </button>
                    `}
                    <button type="button" data-del-port="${inst.name}:${p.port}" class="px-2 py-1 border border-rose-500/50 text-rose-400">删除</button>
                  </div>
                </div>
              `; }).join('')}
            </div>
          </div>
        ` : `
          <div class="p-4 border space-y-3 font-mono text-xs" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-bold" style="color: var(--hud-white);">磁盘快照管理 (${inst.snapshots.length})</span>
              <div class="flex gap-2">
                <button type="button" id="instSnapCreateBtn" class="px-3 py-1.5 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">+ 创建快照</button>
                <button type="button" id="instSnapCloneBtn" class="px-3 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">从快照克隆</button>
              </div>
            </div>
            <div class="space-y-2">
              ${inst.snapshots.map(s => {
                const sid = typeof s === 'object' ? s.id : String(s).split(':')[0];
                const slabel = typeof s === 'object' ? `${s.name || s.id} (${safeNum(s.sizeMb, 0)} MB · ${s.backend || 'cow'})` : s;
                return `
                <div class="p-2.5 border flex flex-wrap items-center justify-between gap-2" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
                  <span style="color: var(--hud-white);">${escapeHtml(slabel)}</span>
                  <div class="flex items-center gap-2">
                    <button type="button" data-clone-snapshot="${escapeHtml(sid)}" class="px-2.5 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">快照克隆</button>
                    <button type="button" data-to-tpl-snapshot="${escapeHtml(sid)}" class="px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">转模板</button>
                    <button type="button" data-rollback-snapshot="${escapeHtml(sid)}" class="px-3 py-1 border border-amber-500 text-amber-400">回滚到此快照</button>
                    <button type="button" data-del-snapshot="${escapeHtml(sid)}" class="px-2.5 py-1 border border-rose-500/50 text-rose-400">删除</button>
                  </div>
                </div>
              `;
              }).join('')}
            </div>
          </div>
        `}
      `;

      root.querySelectorAll('[data-inst-tab]').forEach(b => b.addEventListener('click', () => {
        state.instanceTab = b.dataset.instTab;
        saveState();
        renderComputeModule();
      }));
      root.querySelectorAll('[data-jump-itab]').forEach(b => b.addEventListener('click', () => {
        state.instanceTab = b.dataset.jumpItab;
        saveState();
        renderComputeModule();
      }));

      const instNodeQ = inst.remote && inst.nodeId ? `?nodeId=${encodeURIComponent(inst.nodeId)}` : '';
      window.openRenameNotesModal = function (targetInst) {
        openModal(`重命名与备注 · ${targetInst.name}`, `
          <form id="renameNotesForm" class="space-y-3 font-mono text-xs">
            <div><label class="block mb-1" style="color: var(--hud-dim);">实例名称</label>
              <input id="rnName" type="text" value="${escapeHtml(targetInst.name)}" required class="w-full px-3 py-2 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            <div><label class="block mb-1" style="color: var(--hud-dim);">自定义备注 (支持 Markdown：# 标题、**加粗**、行内代码、- 列表)</label>
              <textarea id="rnNotes" rows="5" placeholder="例如：## 生产 API 节点&#10;- 端口 8080&#10;- **负责人**: Ops" class="w-full px-3 py-2 border bg-transparent font-mono text-xs" style="border-color: var(--hud-line);">${escapeHtml(targetInst.notes || '')}</textarea></div>
            <button type="submit" class="px-4 py-2 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存修改</button>
          </form>
        `);
        document.getElementById('renameNotesForm').addEventListener('submit', async e => {
          e.preventDefault();
          const newName = document.getElementById('rnName').value.trim();
          const notes = document.getElementById('rnNotes').value.trim();
          const res = await apiJson(`/api/v1/instances/${encodeURIComponent(targetInst.name)}`, {
            method: 'PATCH', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ name: newName, notes })
          });
          if (res.ok) { closeModal(); await refreshInstances(); renderHudSecondaryCol('compute'); renderComputeModule(); showToast('已更新名称与备注', 'ok'); }
          else showToast(res.error || '更新失败', 'warn');
        });
      };

      window.openImportOciModal = function () {
        openModal('导入原生 OCI (.tar.gz)', `
          <form id="importOciForm" class="space-y-3 font-mono text-xs">
            <div><label class="block mb-1" style="color: var(--hud-dim);">新实例名称</label>
              <input id="impOciName" type="text" value="oci-${Date.now().toString(36)}" required class="w-full px-3 py-2 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            <div><label class="block mb-1" style="color: var(--hud-dim);">选择 .oci.tar.gz 文件</label>
              <input id="impOciFile" type="file" accept=".tar.gz,.tgz" required class="w-full px-3 py-2 border" style="border-color: var(--hud-line);" /></div>
            <button type="submit" class="px-4 py-2 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">上传并导入</button>
          </form>
        `);
        document.getElementById('importOciForm').addEventListener('submit', async e => {
          e.preventDefault();
          const name = document.getElementById('impOciName').value.trim();
          const file = document.getElementById('impOciFile').files[0];
          if (!file) return;
          const b64 = await new Promise((resolve, reject) => {
            const r = new FileReader();
            r.onload = () => resolve(String(r.result).split(',')[1]);
            r.onerror = reject;
            r.readAsDataURL(file);
          });
          closeModal();
          const res = await window.runAsyncTask({
            title: `导入 OCI 归档 · ${name}`,
            url: '/api/v1/instances/import',
            method: 'POST',
            body: { name, tarBase64: b64 }
          });
          if (res.ok) { await refreshInstances(); renderHudSecondaryCol('compute'); renderComputeModule(); }
        });
      };

      const pwrBtn = document.getElementById('instTogglePowerBtn');
      if (pwrBtn) pwrBtn.addEventListener('click', async () => {
        const act = inst.status === 'running' ? 'stop' : 'start';
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/${act}${instNodeQ}`, { method: 'POST' });
        if (res.ok) {
          await refreshInstances();
          notifyEvent('实例', `${inst.name} 已${act === 'start' ? '启动' : '停止'}`, 'ok');
          if (act === 'start') await discoverInstancePorts(inst);
        } else showToast(res.error || '电源操作失败', 'warn');
      });
      document.getElementById('instPauseResumeBtn')?.addEventListener('click', async () => {
        const act = inst.status === 'paused' ? 'resume' : 'pause';
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/${act}${instNodeQ}`, { method: 'POST' });
        if (res.ok) { await refreshInstances(); renderHudSecondaryCol('compute'); renderComputeModule(); }
        else showToast(res.error || '操作失败', 'warn');
      });
      document.getElementById('instRestartBtn')?.addEventListener('click', async () => {
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/restart${instNodeQ}`, { method: 'POST' });
        if (res.ok) { await refreshInstances(); showToast('实例已重启', 'ok'); }
        else showToast(res.error || '重启失败', 'warn');
      });
      document.getElementById('instRenameBtn')?.addEventListener('click', () => window.openRenameNotesModal(inst));
      document.getElementById('instEditComposeBtn')?.addEventListener('click', () => {
        if (window.openEditComposeModal) window.openEditComposeModal(inst.name);
      });
      document.getElementById('instQuickSnapBtn')?.addEventListener('click', async () => {
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/snapshot`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
        if (res.ok) { showToast(`已创建快照 ${res.snapshot?.name || ''}`, 'ok'); await refreshInstances(); renderComputeModule(); }
        else showToast(res.error || '创建快照失败', 'warn');
      });
      document.getElementById('instNotesEditBtn')?.addEventListener('click', () => window.openRenameNotesModal?.(inst));
      document.getElementById('instEditResBtn')?.addEventListener('click', () => {
        openModal(`编辑硬件配置 · ${inst.name}`, `
          <form id="editResForm" class="space-y-3 font-mono text-xs">
            <div class="grid grid-cols-3 gap-2">
              <div><label class="block mb-1" style="color: var(--hud-dim);">CPU 核数</label><input id="erCpus" type="number" min="1" max="64" value="${safeNum(inst.vcpu, 2)}" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">内存 (MiB)</label><input id="erMem" type="number" min="128" step="128" value="${Math.round(safeNum(inst.ramGiB, 2) * 1024)}" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">磁盘 (MiB)</label><input id="erDisk" type="number" min="1024" step="1024" value="${Math.round(safeNum(inst.cowGiB, 8) * 1024)}" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            </div>
            <div class="flex justify-end gap-2 pt-1">
              <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border" style="border-color: var(--hud-line);">取消</button>
              <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存并应用</button>
            </div>
          </form>
        `);
        document.getElementById('editResForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const cpus = Number(document.getElementById('erCpus').value) || 2;
          const memoryMib = Number(document.getElementById('erMem').value) || 2048;
          const diskMib = Number(document.getElementById('erDisk').value) || 8192;
          const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/resources`, {
            method: 'PATCH', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ cpus, memoryMib, diskMib })
          });
          if (res.ok) {
            closeModal();
            await refreshInstances();
            renderHudSecondaryCol('compute');
            renderComputeModule();
            showToast(`已更新 ${inst.name} 配置为 ${cpus}核 / ${(memoryMib/1024).toFixed(1)}G / ${(diskMib/1024).toFixed(0)}G`, 'ok');
          } else showToast(res.error || '更新资源失败', 'warn');
        });
      });
      document.getElementById('instScaleZeroBtn')?.addEventListener('click', async () => {
        const nextEnabled = !inst.scaleToZero;
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/scale-to-zero`, {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ enabled: nextEnabled, idleTimeoutSecs: 300 })
        });
        if (res.ok) {
          inst.scaleToZero = nextEnabled;
          renderComputeModule();
          showToast(nextEnabled ? `已为 ${inst.name} 开启 Scale-to-Zero (空闲 300s 自动休眠)` : `已为 ${inst.name} 关闭 Scale-to-Zero`, 'ok');
        } else {
          showToast(res.error || '设置失败', 'warn');
        }
      });
      document.getElementById('instCloneNodesBtn')?.addEventListener('click', () => {
        const nodes = state.clusterNodes || [];
        openModal(`复制/克隆到集群节点 · ${inst.name}`, `
          <form id="cloneToNodesForm" class="space-y-3 font-mono text-xs">
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">迁移模式</label>
              <select id="cloneMigrateMode" class="w-full px-2.5 py-1.5 border bg-black text-white" style="border-color: var(--hud-line);">
                <option value="config" selected>仅迁移配置并重新编排（秒级）</option>
                <option value="with_data">带持久化数据卷全量迁移</option>
              </select>
            </div>
            <p style="color: var(--hud-dim);">选择目标节点：</p>
            <div class="space-y-1.5 max-h-52 overflow-y-auto p-2 border" style="border-color: var(--hud-line);">
              ${nodes.length ? nodes.map(n => {
                const nid = n.id || n.nodeId || n.name;
                return `<label class="flex items-center gap-2"><input type="checkbox" name="targetNode" value="${escapeHtml(nid)}" /> <span>${escapeHtml(n.name || nid)}${n.remark ? ` (${escapeHtml(n.remark)})` : ''} (${escapeHtml(n.status || 'online')})</span></label>`;
              }).join('') : '<div style="color: var(--hud-dim);">暂无可用集群节点</div>'}
            </div>
            <div class="flex justify-end gap-2">
              <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border" style="border-color: var(--hud-line);">取消</button>
              <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">开始迁移</button>
            </div>
          </form>
        `);
        document.getElementById('cloneToNodesForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const nodeIds = Array.from(document.querySelectorAll('#cloneToNodesForm input[name="targetNode"]:checked')).map(el => el.value);
          if (!nodeIds.length) { showToast('请至少选择一个目标节点', 'warn'); return; }
          const mode = document.getElementById('cloneMigrateMode')?.value || 'config';
          closeModal();
          const res = await window.runAsyncTask({
            title: `跨节点迁移 (${mode === 'with_data' ? '含数据卷' : '仅配置'}) · ${inst.name}`,
            url: `/api/v1/instances/${encodeURIComponent(inst.name)}/clone-to-nodes`,
            method: 'POST',
            body: { nodeIds, mode },
            onDone: async () => {
              await refreshInstances(true);
              renderHudSecondaryCol('compute');
            }
          });
          if (!res.ok) showToast(res.error || '跨节点克隆失败', 'warn');
        });
      });
      document.getElementById('instAiRemoteBtn')?.addEventListener('click', () => {
        const baseUrl = location.origin;
        const mcpUrl = `${baseUrl}/api/v1/instances/${encodeURIComponent(inst.name)}/mcp`;
        const execUrl = `${baseUrl}/api/v1/instances/${encodeURIComponent(inst.name)}/exec`;
        const snippets = [
          ['Antigravity / Claude Code (MCP Streamable HTTP)', JSON.stringify({ mcpServers: { [`cyanbox-${inst.name}`]: { url: mcpUrl, headers: { Authorization: 'Bearer <YOUR_TOKEN>' } } } }, null, 2)],
          ['Codex CLI (config.toml)', `[mcp_servers.cyanbox_${inst.name.replace(/[^a-z0-9_]/gi, '_')}]\nurl = "${mcpUrl}"\nbearer_token_env_var = "CYANBOX_TOKEN"`],
          ['DeepSeek / OpenAI Tool-Use (REST Exec)', `curl -X POST "${execUrl}" \\\n  -H "Authorization: Bearer $CYANBOX_TOKEN" \\\n  -H "Content-Type: application/json" \\\n  -d '{"cmd": "ls -la /workspace"}'`],
          ['Python Harness', `import requests\nr = requests.post("${execUrl}", headers={"Authorization": f"Bearer {TOKEN}"}, json={"cmd": "uname -a"})\nprint(r.json())`]
        ];
        openModal(`AI 远程接入 · ${inst.name}`, `
          <div class="space-y-3 font-mono text-xs">
            <p style="color: var(--hud-dim);">宿主机侧 MCP + Exec 控制（零膨胀，容器内无需安装任何 AI 客户端）。</p>
            ${snippets.map(([title, code], idx) => `
              <div class="p-2.5 border space-y-1.5" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
                <div class="flex items-center justify-between">
                  <span class="font-bold" style="color: var(--hud-teal);">${escapeHtml(title)}</span>
                  <button type="button" data-copy-ai="${idx}" class="px-2 py-0.5 border text-[10px]" style="border-color: var(--hud-line-strong); color: var(--hud-white);">复制</button>
                </div>
                <pre id="aiSnip${idx}" class="text-[11px] overflow-x-auto whitespace-pre-wrap" style="color: var(--hud-text);">${escapeHtml(code)}</pre>
              </div>
            `).join('')}
          </div>
        `);
        document.querySelectorAll('[data-copy-ai]').forEach(b => b.addEventListener('click', () => {
          const txt = document.getElementById('aiSnip' + b.dataset.copyAi)?.textContent || '';
          navigator.clipboard?.writeText(txt);
          showToast('已复制到剪贴板', 'ok');
        }));
      });
      document.getElementById('instExportOciBtn')?.addEventListener('click', async () => {
        window.showAsyncProgress(`导出 OCI (.tar.gz) · ${inst.name}`, 35, '正在打包原生 OCI 归档...', true);
        try {
          const resp = await fetch(`/api/v1/instances/${encodeURIComponent(inst.name)}/export`, {
            headers: authToken ? { Authorization: `Bearer ${authToken}` } : {}
          });
          if (!resp.ok) {
            const errTxt = await resp.text();
            window.showAsyncProgress(`导出失败 · ${inst.name}`, 100, errTxt || `HTTP ${resp.status}`, false);
            showToast(`导出失败: ${errTxt || resp.status}`, 'warn');
            return;
          }
          window.showAsyncProgress(`导出 OCI (.tar.gz) · ${inst.name}`, 80, '正在接收压缩流...', true);
          const blob = await resp.blob();
          const url = URL.createObjectURL(blob);
          const a = document.createElement('a');
          a.href = url;
          a.download = `${inst.name}.oci.tar.gz`;
          document.body.appendChild(a);
          a.click();
          a.remove();
          setTimeout(() => URL.revokeObjectURL(url), 5000);
          window.showAsyncProgress(`导出完成 · ${inst.name}`, 100, `已完成 (${(blob.size / 1048576).toFixed(2)} MB)`, false);
          showToast(`OCI 归档 ${inst.name}.oci.tar.gz 已下载`, 'ok');
        } catch (err) {
          window.showAsyncProgress(`导出失败 · ${inst.name}`, 100, String(err), false);
          showToast(`导出失败: ${err}`, 'warn');
        }
      });

      if (tab === 'overview') {
        const loadStatsAndLogs = async () => {
          const [st, lg] = await Promise.all([
            apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/stats`),
            apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/logs`)
          ]);
          const sv = document.getElementById('instStatsVal');
          const ss = document.getElementById('instStatsSub');
          const lp = document.getElementById('instLogsPre');
          if (st.ok && sv && ss) {
            sv.textContent = `CPU ${safeFixed(st.cpuPct, 1)}% · 内存 ${safeFixed(st.memUsedMib, 0)}/${safeNum(st.memTotalMib, 2048)} MiB`;
            ss.textContent = `磁盘 ${safeFixed(st.diskUsedMib, 1)} / ${safeNum(st.diskTotalMib, 8192)} MiB`;
          }
          if (lg.ok && lp) { lp.textContent = lg.logs || '暂无日志输出'; lp.scrollTop = lp.scrollHeight; }
        };
        loadStatsAndLogs();
        document.getElementById('instLogsRefreshBtn')?.addEventListener('click', loadStatsAndLogs);
      }
      const discBtn = document.getElementById('instDiscoverBtn');
      if (discBtn) discBtn.addEventListener('click', async () => {
        await discoverInstancePorts(inst);
        showToast(`已完成 ${inst.name} 启动端口探测`, 'ok');
      });
      const delBtn = document.getElementById('instDeleteBtn');
      if (delBtn) delBtn.addEventListener('click', async () => {
        const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}${instNodeQ}`, { method: 'DELETE' });
        if (res.ok) {
          state.selectedInstanceId = null;
          await refreshInstances();
          renderHudSecondaryCol('compute');
          renderComputeModule();
          notifyEvent('实例', `已删除实例 ${inst.name}`, 'warn');
        } else showToast(res.error || '删除实例失败', 'warn');
      });

      if (tab === 'vnc') {
        // Native /vnc.html or ws-scrcpy iframe handles connection, fullscreen, scaling & clipboard
      } else if (tab === 'ssh') {
        mountInstanceTtyZmodem(inst);
        document.getElementById('sshReconnectBtn').addEventListener('click', () => mountInstanceTtyZmodem(inst));
        document.getElementById('sshTestSzBtn').addEventListener('click', () => {
          if (activeTtyWs && activeTtyWs.readyState === WebSocket.OPEN) {
            activeTtyWs.send('sz README.txt\r');
          }
        });
        document.getElementById('instSshUploadInput').addEventListener('change', e => {
          const f = e.target.files[0];
          if (f) uploadFileToInstanceScope(inst, f);
          e.target.value = '';
        });
        const dropZone = document.getElementById('instSshDropZone');
        dropZone.addEventListener('dragover', e => { e.preventDefault(); dropZone.style.borderColor = '#38bdf8'; });
        dropZone.addEventListener('dragleave', () => { dropZone.style.borderColor = 'var(--hud-line)'; });
        dropZone.addEventListener('drop', e => {
          e.preventDefault();
          dropZone.style.borderColor = 'var(--hud-line)';
          const files = e.dataTransfer?.files;
          if (files && files.length) {
            for (const f of files) uploadFileToInstanceScope(inst, f);
          }
        });
      } else if (tab === 'files') {
        mountFileManager(document.getElementById('instanceFileManager'), `inst-${inst.name}`);
      } else if (tab === 'ports') {
        root.querySelectorAll('[data-expose-port]').forEach(b => b.addEventListener('click', async () => {
          const [id, port] = b.dataset.exposePort.split(':');
          const targetInst = state.instances.find(x => x.id === id);
          if (targetInst) await exposeInstancePort(targetInst, Number(port));
        }));
        root.querySelectorAll('[data-add-port]').forEach(b => b.addEventListener('click', () => {
          const targetInst = state.instances.find(x => x.id === b.dataset.addPort);
          if (targetInst) openAddPortModal(targetInst);
        }));
        root.querySelectorAll('[data-del-port]').forEach(b => b.addEventListener('click', async () => {
          const [iname, port] = b.dataset.delPort.split(':');
          const res = await apiJson(`/api/v1/instances/${encodeURIComponent(iname)}/ports?port=${encodeURIComponent(port)}`, { method: 'DELETE' });
          if (res.ok) { await refreshInstances(); renderComputeModule(); showToast('已删除端口 ' + port, 'ok'); }
          else showToast(res.error || '删除端口失败', 'warn');
        }));
      } else if (tab === 'snapshots') {
        root.querySelectorAll('[data-clone-snapshot]').forEach(button => button.addEventListener('click', async () => {
          const id = button.dataset.cloneSnapshot;
          const res = await apiJson(`/api/v1/snapshots/${encodeURIComponent(id)}/clones`, {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ name: inst.name + '-clone-' + Math.floor(Math.random() * 90 + 10) })
          });
          if (res.ok && res.instance) {
            showToast(`快照克隆成功: ${res.instance.name}`, 'ok');
            await refreshInstances();
            state.selectedInstanceId = res.instance.id;
            state.instanceTab = 'overview';
            renderHudSecondaryCol('compute');
            renderComputeModule();
          } else showToast(res.error || '快照克隆失败', 'warn');
        }));
        root.querySelectorAll('[data-to-tpl-snapshot]').forEach(button => button.addEventListener('click', async () => {
          const id = button.dataset.toTplSnapshot;
          const tplName = prompt('输入新只读模板名称 (留空自动生成)', `tpl-${inst.name}-${Math.floor(Math.random()*90+10)}`);
          if (tplName === null) return;
          const res = await apiJson(`/api/v1/snapshots/${encodeURIComponent(id)}/to-template`, {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ templateId: tplName.trim() })
          });
          if (res.ok) {
            showToast(`已转换为只读模板: ${res.template?.id || tplName}`, 'ok');
            const t = await apiJson('/api/v1/templates');
            if (t.ok && Array.isArray(t.templates)) state.templatesList = t.templates;
          } else showToast(res.error || '转模板失败', 'warn');
        }));
        root.querySelectorAll('[data-del-snapshot]').forEach(button => button.addEventListener('click', async () => {
          const id = button.dataset.delSnapshot;
          const res = await apiJson(`/api/v1/snapshots?id=${encodeURIComponent(id)}`, { method: 'DELETE' });
          if (res.ok) { showToast('快照已删除', 'ok'); await refreshInstances(); renderComputeModule(); }
          else showToast(res.error || '删除快照失败', 'warn');
        }));
        root.querySelectorAll('[data-rollback-snapshot]').forEach(button => button.addEventListener('click', async () => {
          if (!confirm('回滚会覆盖当前实例的修改，确定继续？')) return;
          const id = button.dataset.rollbackSnapshot;
          const res = await apiJson(`/api/v1/instances/${encodeURIComponent(inst.name)}/snapshots/${encodeURIComponent(id)}/rollback`, { method: 'POST' });
          if (res.ok) { showToast('快照回滚完成', 'ok'); await refreshInstances(); renderComputeModule(); }
          else showToast(res.error || '快照回滚失败', 'warn');
        }));
        document.getElementById('instSnapCreateBtn').addEventListener('click', async () => {
          const res = await apiJson('/api/v1/snapshots', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ instance: inst.name })
          });
          if (res.ok && res.snapshot) {
            inst.snapshots = inst.snapshots || [];
            inst.snapshots.push(res.snapshot.id + ':' + res.snapshot.name);
            renderComputeModule();
          } else showToast(res.error || '创建快照失败', 'warn');
        });
        document.getElementById('instSnapCloneBtn').addEventListener('click', async () => {
          const firstSnap = (inst.snapshots && inst.snapshots[0]) ? String(inst.snapshots[0]).split(':')[0] : '';
          if (!firstSnap) { showToast('请先创建快照', 'warn'); return; }
          const res = await apiJson(`/api/v1/snapshots/${encodeURIComponent(firstSnap)}/clones`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ name: inst.name + '-clone-' + Math.floor(Math.random() * 90 + 10) })
          });
          if (res.ok && res.instance) {
            await refreshInstances();
            state.selectedInstanceId = res.instance.id;
            state.instanceTab = 'overview';
            renderHudSecondaryCol('compute');
            renderComputeModule();
          } else showToast(res.error || '克隆快照失败', 'warn');
        });
      }
    }

    let marketQuery = '';
