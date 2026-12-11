    function renderTemplatesModule() {
      const root = document.getElementById('hud-mod-templates');
      const liveCommunity = state.communityOci.length ? state.communityOci : COMMUNITY_OCI;
      const filteredCommunity = liveCommunity.filter(c =>
        !marketQuery || ((c.title || '') + (c.desc || '') + (c.source || '') + (c.image || '')).toLowerCase().includes(marketQuery.toLowerCase())
      );
      const liveTemplates = state.templatesList.length ? state.templatesList : [];
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">14 精简沙盒与社区镜像市场 (${liveTemplates.length || 14} 模板)</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">共享 cyanbox/base:13 + wqy-microhei · Snapshot -> 转模板 -> CoW 克隆 · 支持自定义新建模板</p>
          </div>
          <div class="flex items-center gap-2">
            <button type="button" id="createCustomTplBtn" class="min-h-[36px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建模板</button>
            <input id="marketSearchInput" type="search" value="${escapeHtml(marketQuery)}" placeholder="搜索镜像、用途或来源..."
              class="min-h-[36px] w-64 px-3 py-1 border font-mono text-xs bg-transparent focus:outline-none" style="border-color: var(--hud-line-strong); color: var(--hud-white);" />
          </div>
        </div>

        <div>
          <div class="font-mono text-xs mb-2.5" style="color: var(--hud-dim);">原生六大隔离盒 (Box Families)</div>
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
            ${(liveTemplates.length ? liveTemplates.filter(t => !marketQuery || (t.id + t.family + t.image).toLowerCase().includes(marketQuery.toLowerCase())).map(t => ({
              box: `${t.id} (${t.family})`, items: t.packages || [], desc: `镜像 ${t.image} · ${t.cpus}核/${t.memory_mib}M`, image: t.image, port: (t.ports && t.ports[0]) || 8080, tplId: t.id
            })) : SIX_BOXES).map(b => `
              <div class="p-4 border flex flex-col justify-between gap-3 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div>
                  <div class="flex items-center justify-between mb-1.5">
                    <span class="font-display text-base font-bold" style="color: var(--hud-white);">${escapeHtml(b.box)}</span>
                    <span class="font-mono text-[10px] px-1.5 py-0.5 border" style="border-color: var(--hud-line); color: var(--hud-teal);">:${b.port}</span>
                  </div>
                  <p class="text-xs mb-2" style="color: var(--hud-dim);">${escapeHtml(b.desc)}</p>
                  <div class="font-mono text-[11px] truncate" style="color: var(--hud-text);">${escapeHtml((b.items || []).slice(0, 5).join(' · '))}</div>
                </div>
                <div class="flex items-center gap-2">
                  <button type="button" data-launch-tpl="${escapeHtml(b.tplId || 'agent')}" data-launch-img="${escapeHtml(b.image)}" data-launch-name="${escapeHtml(b.box)}" data-launch-port="${b.port}"
                    class="min-h-[34px] flex-1 border font-mono text-xs hover:opacity-80" style="border-color: var(--hud-line-strong); color: var(--hud-white);">
                    一键启动
                  </button>
                  <button type="button" data-cow-clone-tpl="${escapeHtml(b.tplId || 'agent')}"
                    class="min-h-[34px] px-2.5 border font-mono text-xs hover:opacity-80" style="border-color: var(--hud-teal); color: var(--hud-teal);">
                    模板 CoW 克隆
                  </button>
                  <button type="button" data-del-tpl="${escapeHtml(b.tplId || b.box)}"
                    class="min-h-[34px] px-2.5 border border-rose-500/60 text-rose-400 font-mono text-xs hover:opacity-80">
                    删除
                  </button>
                </div>
              </div>
            `).join('')}
          </div>
        </div>

        <div>
          <div class="font-mono text-xs mb-2.5" style="color: var(--hud-dim);">社区优选 OCI 目录 (实时中文检索 · ${filteredCommunity.length})</div>
          <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
            ${filteredCommunity.map(c => {
              const cPort = Array.isArray(c.ports) ? (c.ports[0] || 8080) : (c.port || 8080);
              return `
              <div class="p-4 border flex flex-col justify-between gap-3" style="background: var(--hud-panel); border-color: var(--hud-line);">
                <div>
                  <div class="flex items-center justify-between mb-1">
                    <span class="font-mono text-[10px] px-1.5 py-0.5 border" style="border-color: var(--hud-line); color: var(--hud-pink);">${escapeHtml(c.source)}</span>
                    <span class="font-mono text-[10px] truncate" style="color: var(--hud-dim);">${escapeHtml(c.image)}</span>
                  </div>
                  <div class="font-display text-sm font-bold mt-1.5" style="color: var(--hud-white);">${escapeHtml(c.title)}</div>
                  <p class="text-xs mt-1 leading-relaxed" style="color: var(--hud-dim);">${escapeHtml(c.desc)}</p>
                </div>
                <button type="button" data-launch-hub="1" data-launch-img="${escapeHtml(c.image)}" data-launch-name="${escapeHtml(c.source)}" data-launch-port="${cPort}"
                  class="min-h-[34px] w-full font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">
                  拉取并运行
                </button>
              </div>
            `; }).join('')}
          </div>
        </div>
      `;

      const inp = document.getElementById('marketSearchInput');
      inp.addEventListener('input', () => { marketQuery = inp.value; renderTemplatesModule(); document.getElementById('marketSearchInput').focus(); });
      document.getElementById('createCustomTplBtn')?.addEventListener('click', () => {
        openModal('新建自定义模板', `
          <form id="createCustomTplForm" class="space-y-3 font-mono text-xs">
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2">
              <div><label class="block mb-1" style="color: var(--hud-dim);">模板 ID / 名称</label><input id="ctId" required placeholder="my-python-ai" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">基础镜像 (可选)</label><input id="ctImg" placeholder="cyanbox/base:13" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            </div>
            <div><label class="block mb-1" style="color: var(--hud-dim);">APT 软件包列表 (空格或逗号分隔)</label><input id="ctPkgs" placeholder="python3 python3-pip git curl" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            <div><label class="block mb-1" style="color: var(--hud-dim);">Dockerfile (可选，优先于软件包列表)</label><textarea id="ctDockerfile" rows="4" placeholder="FROM cyanbox/base:13&#10;RUN apt-get update..." class="w-full p-2 border bg-transparent" style="border-color: var(--hud-line);"></textarea></div>
            <div><label class="block mb-1" style="color: var(--hud-dim);">Compose YAML (可选)</label><textarea id="ctCompose" rows="4" placeholder="services:..." class="w-full p-2 border bg-transparent" style="border-color: var(--hud-line);"></textarea></div>
            <label class="flex items-center gap-2"><input id="ctBuildNow" type="checkbox" /> <span>立即执行 docker build 构建 OCI 镜像</span></label>
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">目标集群节点 (默认本机，可多选并行部署)</label>
              <div class="flex flex-wrap gap-3 p-2 border" style="border-color: var(--hud-line);">
                <label class="flex items-center gap-1"><input type="checkbox" name="aiTargetNode" value="" checked /> <span>本机</span></label>
                ${(state.clusterNodes || []).map(n => `<label class="flex items-center gap-1"><input type="checkbox" name="aiTargetNode" value="${escapeHtml(n.id || n.nodeId || '')}" /> <span>${escapeHtml(n.name || n.id)}${n.remark ? ` (${escapeHtml(n.remark)})` : ''}</span></label>`).join('')}
              </div>
            </div>
            <div class="flex justify-end gap-2">
              <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border" style="border-color: var(--hud-line);">取消</button>
              <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存模板</button>
            </div>
          </form>
        `);
        document.getElementById('createCustomTplForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const res = await apiJson('/api/v1/templates', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              id: document.getElementById('ctId').value.trim(),
              image: document.getElementById('ctImg').value.trim(),
              packages: document.getElementById('ctPkgs').value.trim(),
              dockerfile: document.getElementById('ctDockerfile').value,
              composeYaml: document.getElementById('ctCompose').value,
              buildNow: document.getElementById('ctBuildNow').checked
            })
          });
          closeModal();
          if (res.ok) {
            showToast('自定义模板已创建', 'ok');
            const t = await apiJson('/api/v1/templates');
            if (t.ok && Array.isArray(t.templates)) state.templatesList = t.templates;
            renderTemplatesModule();
          } else showToast(res.error || '创建模板失败', 'warn');
        });
      });
      root.querySelectorAll('[data-del-tpl]').forEach(btn => btn.addEventListener('click', async () => {
        const tid = btn.dataset.delTpl;
        if (!confirm(`确认删除模板 ${tid} ?`)) return;
        const r = await apiJson(`/api/v1/templates/${encodeURIComponent(tid)}`, { method: 'DELETE' });
        if (r.ok) {
          showToast(`已删除模板 ${tid}`, 'ok');
          const t = await apiJson('/api/v1/templates');
          if (t.ok && Array.isArray(t.templates)) state.templatesList = t.templates;
          renderTemplatesModule();
        } else showToast(r.error || '删除模板失败', 'warn');
      }));
      root.querySelectorAll('[data-cow-clone-tpl]').forEach(btn => btn.addEventListener('click', async () => {
        const tplId = btn.dataset.cowCloneTpl;
        const res = await window.runAsyncTask({
          title: `模板 CoW 克隆 · ${tplId}`,
          url: '/api/v1/templates/clone',
          method: 'POST',
          body: { templateId: tplId }
        });
        if (res.ok && res.instance) {
          await refreshInstances();
          state.computeLeftMode = 'instance';
          state.selectedInstanceId = res.instance.id;
          saveState();
          openHudModule('compute');
        }
      }));
      root.querySelectorAll('[data-launch-img]').forEach(btn => btn.addEventListener('click', async () => {
        const nm = (btn.dataset.launchTpl || 'box').replace(/[^a-z0-9-]/gi, '').slice(0, 10) + '-' + Math.floor(Math.random() * 900 + 100);
        const port = Number(btn.dataset.launchPort) || 8080;
        const isHub = btn.dataset.launchHub === '1';
        let targetUrl = undefined;
        if (!isHub && btn.dataset.launchTpl === 'kiosk') {
          targetUrl = prompt('请输入 Kiosk 锁定目标网址 / 域名 (Target URL)', 'https://example.com');
          if (!targetUrl || !targetUrl.trim()) { showToast('kiosk 模板必须填写目标网址', 'warn'); return; }
        }
        const res = await window.runAsyncTask({
          title: `拉取镜像并启动 · ${btn.dataset.launchName || nm}`,
          url: isHub ? '/api/v1/hub' : '/api/v1/instances',
          method: 'POST',
          body: isHub ? { name: nm, image: btn.dataset.launchImg, port } : { name: nm, templateId: btn.dataset.launchTpl, targetUrl, image: btn.dataset.launchImg, ports: [port] }
        });
        if (res.ok && res.instance) {
          await refreshInstances();
          state.computeLeftMode = 'instance';
          state.selectedInstanceId = res.instance.id;
          state.instanceTab = 'ports';
          saveState();
          openHudModule('compute');
        }
      }));
    }

    let appStoreQuery = '', appStoreCat = '全部', appStoreSubCat = '全部', appStorePage = 0, appStoreLoaded = false;
    async function loadAppStorePage() {
      const d = await apiJson(`/api/v1/appstore?q=${encodeURIComponent(appStoreQuery)}&cat=${encodeURIComponent(appStoreCat)}&limit=60&offset=${appStorePage * 60}`);
      if (d.ok && Array.isArray(d.items)) {
        state.appStoreItems = d.items;
        state.appStoreTotal = d.total;
        appStoreLoaded = true;
      }
      renderAppStoreModule();
    }
    function renderAppStoreModule() {
      const root = document.getElementById('hud-mod-appstore');
      const baseCats = ['全部', '单文件/单二进制', 'Docker/Compose', '开发与代码', 'AI 与大模型', '建站与博客', '网盘与相册', '监控与运维', '影音与阅读', '笔记与知识库', '数据库与存储', '网络与代理', '游戏与智能家居'];
      const rawItems = appStoreLoaded ? state.appStoreItems : (state.appStoreItems.length ? state.appStoreItems : APP_STORE_ITEMS);
      const catMatches = (item, c) => c === '全部'
        || (c === '单文件/单二进制' && item.deploy_mode === 'binary')
        || (c === 'Docker/Compose' && item.deploy_mode !== 'binary')
        || item.category === c
        || (Array.isArray(item.stack_tags) && item.stack_tags.includes(c));
      const cats = baseCats.filter(c => c === '全部' || rawItems.some(i => catMatches(i, c)));
      const catFiltered = rawItems.filter(i => catMatches(i, appStoreCat));
      const subCounts = new Map();
      catFiltered.forEach(i => {
        if (!i.subcategory) return;
        subCounts.set(i.subcategory, (subCounts.get(i.subcategory) || 0) + 1);
      });
      const subCats = ['全部'];
      let hasOtherSub = false;
      for (const [sc, cnt] of subCounts.entries()) {
        if (cnt >= 2) subCats.push(sc);
        else hasOtherSub = true;
      }
      if (hasOtherSub && subCats.length > 1) subCats.push('其他');
      const items = catFiltered.filter(item => {
        if (appStoreSubCat === '全部') return true;
        if (appStoreSubCat === '其他') return !item.subcategory || (subCounts.get(item.subcategory) || 0) < 2;
        return item.subcategory === appStoreSubCat;
      });
      const pages = Math.max(1, Math.ceil(state.appStoreTotal / 60));
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">应用商店 (${appStoreLoaded ? state.appStoreTotal : items.length})</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">一键安装 Docker/Compose · 单二进制 · awesome-selfhosted · 1Panel localApps.zip</p>
          </div>
          <input id="appStoreSearch" type="search" value="${escapeHtml(appStoreQuery)}" placeholder="搜索应用名称或说明..."
            class="min-h-[36px] w-64 px-3 py-1 border font-mono text-xs bg-transparent focus:outline-none" style="border-color: var(--hud-line-strong); color: var(--hud-white);" />
        </div>
        <div class="flex flex-wrap gap-1.5">
          ${cats.map(c => `
            <button type="button" data-appcat="${c}" class="min-h-[32px] px-2.5 py-1 border font-mono text-xs"
              style="border-color:${appStoreCat === c ? 'var(--hud-white)' : 'var(--hud-line)'};background:${appStoreCat === c ? 'var(--hud-panel-2)' : 'transparent'};color:${appStoreCat === c ? 'var(--hud-white)' : 'var(--hud-dim)'};">
              ${c}
            </button>
          `).join('')}
        </div>
        ${subCats.length > 1 ? `
        <div class="flex flex-wrap items-center gap-1.5">
          <span class="font-mono text-[10px]" style="color: var(--hud-dim);">子分类:</span>
          ${subCats.map(sc => `
            <button type="button" data-appsubcat="${escapeHtml(sc)}" class="px-2 py-0.5 border font-mono text-[10px]"
              style="border-color:${appStoreSubCat === sc ? 'var(--hud-teal)' : 'var(--hud-line)'};color:${appStoreSubCat === sc ? 'var(--hud-teal)' : 'var(--hud-dim)'};">
              ${escapeHtml(sc)}
            </button>
          `).join('')}
        </div>` : ''}
        <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
          ${items.map(a => {
            const hasCompose = Boolean(a.compose || a.composeYaml || a.compose_yaml);
            const isBinary = a.deploy_mode === 'binary' || a.deploy_type === 'single-binary';
            const hasRecipe = Boolean(a.verified || a.recipe || hasCompose || isBinary || ['awesome-wordpress', 'awesome-memos', '1panel-vocechat'].includes(a.id));
            const letterBadge = escapeHtml(((a.title || a.name || 'A').trim()[0] || 'A').toUpperCase());
            const iconHtml = a.icon
              ? `<span class="relative w-8 h-8 shrink-0 inline-flex items-center justify-center rounded border font-mono font-bold text-xs" style="border-color: var(--hud-line); background: var(--hud-panel-2); color: var(--hud-teal);"><img src="${escapeHtml(a.icon)}" alt="" class="w-8 h-8 object-contain rounded" onerror="this.style.display='none';this.nextElementSibling.style.display='flex'" /><span class="hidden w-full h-full items-center justify-center">${letterBadge}</span></span>`
              : `<span class="w-8 h-8 shrink-0 inline-flex items-center justify-center rounded border font-mono font-bold text-xs" style="border-color: var(--hud-line); background: var(--hud-panel-2); color: var(--hud-teal);">${letterBadge}</span>`;
            const stackTags = Array.isArray(a.stack_tags) && a.stack_tags.length ? a.stack_tags : [a.deploy_type || 'Docker/Compose'];
            const summaryTxt = a.summary || a.desc || '开箱即用的开源自托管应用';
            return `
            <div class="p-4 border flex flex-col justify-between gap-3 hud-reticle" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div>
                <div class="flex items-center justify-between gap-2 font-mono text-[10px]">
                  <span style="color: var(--hud-teal);">${escapeHtml(a.category || a.cat || '应用')}</span>
                  <span style="color: var(--hud-dim);">:${a.port || 8080}</span>
                </div>
                <div class="flex items-center gap-2.5 mt-2">
                  ${iconHtml}
                  <div class="font-display text-base font-bold truncate" style="color: var(--hud-white);">${escapeHtml(a.title || a.name)}</div>
                </div>
                <div class="flex flex-wrap gap-1 mt-2">
                  ${stackTags.map(t => `<span class="px-1.5 py-0.5 border font-mono text-[10px]" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(t)}</span>`).join('')}
                </div>
                <p class="text-xs mt-2 leading-relaxed line-clamp-3" style="color: var(--hud-dim);">${escapeHtml(summaryTxt)}</p>
              </div>
              <div class="flex items-center gap-2">
                <button type="button" data-app-detail="${escapeHtml(a.id)}" class="min-h-[34px] flex-1 border font-mono text-xs" style="border-color: var(--hud-line-strong); color: var(--hud-white);">查看详情</button>
                ${hasRecipe ? `<button type="button" data-install-app="${escapeHtml(a.id)}" data-install-port="${a.port || 8080}" class="min-h-[34px] flex-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">一键安装</button>` : ''}
              </div>
            </div>
          `; }).join('')}
        </div>
        <nav class="flex items-center gap-3" aria-label="应用商店分页">
          <button type="button" data-apppage="prev" ${appStorePage === 0 ? 'disabled' : ''}>上一页</button>
          <span>第 ${appStorePage + 1} / ${pages} 页</span>
          <button type="button" data-apppage="next" ${appStorePage + 1 >= pages ? 'disabled' : ''}>下一页</button>
        </nav>
      `;

      const inp = document.getElementById('appStoreSearch');
      inp.addEventListener('input', e => { if (!e.target.value) { appStoreQuery = ''; appStorePage = 0; loadAppStorePage(); } });
      inp.addEventListener('change', e => { appStoreQuery = e.target.value; appStorePage = 0; loadAppStorePage(); });
      inp.addEventListener('keydown', e => { if (e.key === 'Enter') { appStoreQuery = e.target.value; appStorePage = 0; loadAppStorePage(); } });
      root.querySelectorAll('[data-apppage]').forEach(b => b.addEventListener('click', () => {
        appStorePage += b.dataset.apppage === 'next' ? 1 : -1; loadAppStorePage();
      }));
      root.querySelectorAll('[data-appcat]').forEach(b => b.addEventListener('click', () => {
        appStoreCat = b.dataset.appcat; appStoreSubCat = '全部'; appStorePage = 0; loadAppStorePage();
      }));
      root.querySelectorAll('[data-appsubcat]').forEach(b => b.addEventListener('click', () => {
        appStoreSubCat = b.dataset.appsubcat; renderAppStoreModule();
      }));
      root.querySelectorAll('[data-app-detail]').forEach(b => b.addEventListener('click', () => {
        const a = items.find(x => x.id === b.dataset.appDetail);
        if (!a) return;
        const hpUrl = a.homepage_url || a.url || 'https://github.com/awesome-selfhosted/awesome-selfhosted';
        const docsUrl = a.docs_url || (hpUrl.replace(/\/$/, '') + '/docs');
        const repoUrl = a.repo_url || `https://github.com/search?q=${encodeURIComponent(a.name || a.id)}`;
        openModal(`应用详情 · ${a.title || a.name}`, `
          <div class="space-y-3 font-mono text-xs">
            <div class="p-3 border" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
              <div class="font-bold text-sm mb-1" style="color: var(--hud-white);">应用简介</div>
              <p style="color: var(--hud-text);">${escapeHtml(a.summary || a.desc || '开箱即用的开源自托管服务。')}</p>
            </div>
            <div class="flex flex-wrap gap-2">
              <a href="${escapeHtml(hpUrl)}" target="_blank" rel="noopener" class="px-3 py-1.5 border underline" style="border-color: var(--hud-line-strong); color: var(--hud-teal);">官方网站</a>
              <a href="${escapeHtml(docsUrl)}" target="_blank" rel="noopener" class="px-3 py-1.5 border underline" style="border-color: var(--hud-line-strong); color: var(--hud-teal);">文档说明</a>
              <a href="${escapeHtml(repoUrl)}" target="_blank" rel="noopener" class="px-3 py-1.5 border underline" style="border-color: var(--hud-line-strong); color: var(--hud-teal);">开源社区</a>
            </div>
            <div class="p-3 border space-y-1" style="border-color: var(--hud-line);">
              <div class="font-bold" style="color: var(--hud-white);">核心特性</div>
              <div style="color: var(--hud-dim);">分类: ${escapeHtml(a.category || a.cat || '-')} · 技术栈: ${escapeHtml((a.stack_tags || []).join(', ') || a.deploy_type || 'docker')} · 默认端口: ${a.port || 8080}</div>
            </div>
          </div>
        `);
      }));
      root.querySelectorAll('[data-install-app]').forEach(b => b.addEventListener('click', async () => {
        const a = items.find(x => x.id === b.dataset.installApp) || { id: b.dataset.installApp, port: Number(b.dataset.installPort) || 8080 };
        const [freePortRes, dbRes] = await Promise.all([
          apiJson('/api/v1/ports/free').catch(() => ({ ok: false })),
          apiJson('/api/v1/databases').catch(() => ({ ok: false }))
        ]);
        const defaultWebPort = (freePortRes.ok && freePortRes.port) ? freePortRes.port : (a.port || 8080);
        const dbList = (dbRes.ok && Array.isArray(dbRes.databases)) ? dbRes.databases : (state.databases || []);
        const versions = Array.isArray(a.versions) && a.versions.length ? a.versions : [{
          version: 'latest',
          deploy_mode: a.deploy_mode || 'compose',
          port: a.port || defaultWebPort,
          compose: a.compose || a.composeYaml || a.compose_yaml || '',
          start_cmd: a.start_cmd || '',
          source: a.source || 'catalog'
        }];
        const firstVer = versions[0];
        const initMode = firstVer.deploy_mode || a.deploy_mode || 'compose';
        const sanitizeComposeNet = y => String(y || '').replace(/1panel-network/g, 'cyanbox-net').replace(/driver:\s*bridge/g, 'external: true');
        const autoDbName = `${(a.id || 'app').replace(/[^a-zA-Z0-9_-]/g, '_').replace(/-/g, '_').slice(0, 12)}_${Math.random().toString(16).slice(2, 10)}`;
        const initialCompose = sanitizeComposeNet(firstVer.compose || a.compose || a.composeYaml || a.compose_yaml || '');
        openModal(`安装应用 · ${a.title || a.name || a.id}`, `
          <form id="appInstallForm" class="space-y-3 font-mono text-xs">
            <div class="grid grid-cols-1 md:grid-cols-3 gap-2">
              <div><label class="block mb-1" style="color: var(--hud-dim);">版本 / 来源</label>
                <select id="aiVersion" class="w-full px-2.5 py-1.5 border bg-black text-white" style="border-color: var(--hud-line);">
                  ${versions.map((ver, idx) => `<option value="${idx}">${escapeHtml(ver.version || 'latest')} (${escapeHtml(ver.deploy_mode || 'compose')} · ${escapeHtml(ver.source || '')})</option>`).join('')}
                </select>
              </div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">Web 端口 (自动探测空闲)</label><input id="aiPort" type="number" value="${defaultWebPort}" required class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">绑定已有数据库 (可选)</label>
                <select id="aiBindDb" class="w-full px-2.5 py-1.5 border bg-black text-white" style="border-color: var(--hud-line);">
                  <option value="">自动创建新数据库</option>
                  ${dbList.map(d => `<option value="${escapeHtml(d.id)}">${escapeHtml(d.engine)} · ${escapeHtml(d.db || d.name)} (${escapeHtml(d.host)})</option>`).join('')}
                </select>
              </div>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-4 gap-2">
              <input id="aiName" value="${escapeHtml((a.id || 'app').slice(0, 14))}" placeholder="实例名称" class="px-2 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
              <input id="aiCpus" type="number" value="2" min="1" max="16" placeholder="CPU 核" class="px-2 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
              <input id="aiRam" type="number" value="1024" min="256" placeholder="内存 MiB" class="px-2 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
              <select id="aiKind" class="px-2 py-1.5 border bg-black text-white" style="border-color: var(--hud-line);">
                <option value="container" selected>Container (默认)</option>
                <option value="microvm">MicroVM</option>
              </select>
            </div>
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">环境变量 (可视化配置，自动避开 *_URL/*_HOST 误填密码)</label>
              <div id="aiVisualEnvBox" class="space-y-1.5 mb-2"></div>
              <input id="aiEnv" placeholder="额外环境变量 KEY=VAL，逗号或换行分隔 (例如 TZ=Asia/Shanghai)" class="w-full px-2 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
            </div>
            <div id="aiDbHelperCard" class="hidden p-2.5 border space-y-1.5" style="border-color: var(--hud-teal); background: var(--hud-panel-2);"></div>
            <div id="aiBinaryBox" class="${initMode === 'binary' ? '' : 'hidden'} space-y-2 p-2.5 border" style="border-color: var(--hud-teal);">
              <div class="text-[11px]" style="color: var(--hud-teal);">单二进制直跑模式 (下载至 ~/.cyanbox/apps/&lt;name&gt;/ 并作为托管进程运行)</div>
              <div>
                <label class="block mb-1" style="color: var(--hud-dim);">可编辑启动命令 (支持 \${PORT})</label>
                <input id="aiStartCmd" value="${escapeHtml(firstVer.start_cmd || a.start_cmd || './app serve --http=0.0.0.0:${PORT}')}" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
              </div>
            </div>
            <div id="aiComposeBox" class="${initMode === 'binary' ? 'hidden' : ''}">
              <label class="block mb-1" style="color: var(--hud-dim);">Docker Compose YAML 编排配方</label>
              <textarea id="aiCompose" rows="13" style="min-height: 260px; border-color: var(--hud-line);" placeholder="Docker Compose YAML..." class="w-full p-2.5 border bg-transparent font-mono text-xs">${escapeHtml(initialCompose)}</textarea>
            </div>
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">目标集群节点 (默认本机，可多选并行部署)</label>
              <div class="flex flex-wrap gap-3 p-2 border" style="border-color: var(--hud-line);">
                <label class="flex items-center gap-1"><input type="checkbox" name="aiTargetNode" value="" checked /> <span>本机</span></label>
                ${(state.clusterNodes || []).map(n => `<label class="flex items-center gap-1"><input type="checkbox" name="aiTargetNode" value="${escapeHtml(n.id || n.nodeId || '')}" /> <span>${escapeHtml(n.name || n.id)}${n.remark ? ` (${escapeHtml(n.remark)})` : ''}</span></label>`).join('')}
              </div>
            </div>
            <div class="flex justify-end gap-2">
              <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border" style="border-color: var(--hud-line);">取消</button>
              <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">确认安装</button>
            </div>
          </form>
        `);
        const renderVisualEnv = (yamlTxt) => {
          const box = document.getElementById('aiVisualEnvBox');
          if (!box) return;
          const pairs = [];
          const seen = new Set();
          let inEnv = false;
          for (const rawLine of String(yamlTxt || '').split('\n')) {
            const line = rawLine.replace(/\r$/, '');
            if (/^\s*environment:\s*$/.test(line)) { inEnv = true; continue; }
            if (inEnv) {
              if (/^\s{4,}[A-Za-z0-9_.-]+\s*:/.test(line) || /^\s*-\s*[A-Za-z0-9_.-]+=/.test(line)) {
                const m1 = line.match(/^\s*-\s*([A-Za-z0-9_.-]+)=(.*)$/);
                const m2 = line.match(/^\s*([A-Za-z0-9_.-]+)\s*:\s*(.*)$/);
                const k = (m1 ? m1[1] : m2 ? m2[1] : '').trim();
                let v = (m1 ? m1[2] : m2 ? m2[2] : '').trim().replace(/^["']|["']$/g, '');
                if (k && /^[A-Z][A-Z0-9_]*$/.test(k) && !seen.has(k)) {
                  seen.add(k);
                  const isUrlOrHost = /(_URL|_URI|_HOST|_DOMAIN|_ORIGIN)$/i.test(k);
                  if (!v && !isUrlOrHost && /(_SECRET|_PASSWORD|_PASS|_TOKEN|_KEY)$/i.test(k)) {
                    v = Math.random().toString(36).slice(2, 10) + Math.random().toString(36).slice(2, 10);
                  }
                  pairs.push([k, v]);
                }
              } else if (line.trim() && !/^\s*#/.test(line)) {
                inEnv = false;
              }
            }
          }
          box.innerHTML = pairs.length ? pairs.map(([k, v]) => `
            <div class="grid grid-cols-12 gap-1.5 items-center">
              <span class="col-span-5 truncate text-[11px]" style="color: var(--hud-teal);">${escapeHtml(k)}</span>
              <input data-venv-key="${escapeHtml(k)}" value="${escapeHtml(v)}" class="col-span-7 px-2 py-1 border bg-transparent text-[11px]" style="border-color: var(--hud-line);" />
            </div>
          `).join('') : '';
        };
        renderVisualEnv(initialCompose);
        document.getElementById('aiBindDb')?.addEventListener('change', ev => {
          const found = dbList.find(x => x.id === ev.target.value);
          const template = document.getElementById('aiCompose').value;
          const engine = /WORDPRESS_DB_|MYSQL_|MARIADB_/i.test(template) ? 'mysql' : /POSTGRES_|postgres(?:ql)?:\/\/|DATABASE_URL/i.test(template) ? 'postgres' : '';
          const previewName = autoDbName;
          const d = found ? { ...found, user: found.user || found.username || 'root', pass: found.pass || found.password || '' } : engine ? { name: previewName, engine, user: 'root', pass: '' } : null;
          const envInp = document.getElementById('aiEnv');
          const helper = document.getElementById('aiDbHelperCard');
          if (!d) { helper?.classList.add('hidden'); return; }
          const dName = d.db || d.name || 'app';
          const eng = String(d.engine || 'postgres').toLowerCase();
          const dPort = eng.includes('mysql') || eng.includes('maria') ? '3306' : eng.includes('redis') ? '6379' : eng.includes('mongo') ? '27017' : '5432';
          const internalHost = `cyanbox-db-${dName}`;
          const scheme = eng.includes('postgres') ? 'postgres' : eng.includes('mongo') ? 'mongodb' : eng.includes('redis') ? 'redis' : 'mysql';
          const dbUrl = `${scheme}://${d.user}:${d.pass}@${internalHost}:${dPort}/${dName}`;
          if (helper) {
            helper.classList.remove('hidden');
            const fields = [
              ['Container Host:Port', `${internalHost}:${dPort}`],
              ['User', d.user || ''],
              ['Password', d.pass || ''],
              ['Database', dName],
              ['DSN', dbUrl]
            ];
            helper.innerHTML = `
              <div class="text-[11px] font-bold" style="color: var(--hud-teal);">数据库连接助手 · ${escapeHtml(d.engine)} (${escapeHtml(dName)})</div>
              <div class="grid grid-cols-1 md:grid-cols-2 gap-1.5 text-[10px]">
                ${fields.map(([lbl, val], i) => `
                  <div class="flex items-center justify-between gap-1 px-2 py-1 border" style="border-color: var(--hud-line);">
                    <span class="truncate"><b style="color: var(--hud-dim);">${lbl}:</b> ${escapeHtml(val)}</span>
                    <button type="button" data-copy-db="${i}" class="px-1.5 py-0.5 border shrink-0" style="border-color: var(--hud-line-strong);">复制</button>
                  </div>
                `).join('')}
              </div>
            `;
            helper.querySelectorAll('[data-copy-db]').forEach(btn => btn.addEventListener('click', () => {
              if (typeof copyText === 'function') copyText(fields[Number(btn.dataset.copyDb)][1], fields[Number(btn.dataset.copyDb)][0]);
            }));
          }
          // Dynamically update all matching DB visual inputs (*_DB_HOST, POSTGRES_*, MYSQL_*, DATABASE_URL)
          document.querySelectorAll('#aiVisualEnvBox [data-venv-key]').forEach(inp => {
            const k = inp.dataset.venvKey || '';
            if (/_DB_HOST$/i.test(k) || /^(DB_HOST|POSTGRES_HOST|MYSQL_HOST|MARIADB_HOST)$/i.test(k)) {
              inp.value = k.includes('WORDPRESS') ? `${internalHost}:${dPort}` : internalHost;
            } else if (/_DB_PORT$/i.test(k) || /^(DB_PORT|POSTGRES_PORT|MYSQL_PORT)$/i.test(k)) {
              inp.value = dPort;
            } else if (/_DB_NAME$/i.test(k) || /^(DB_NAME|POSTGRES_DB|MYSQL_DATABASE|MARIADB_DATABASE)$/i.test(k)) {
              inp.value = dName;
            } else if (/_DB_USER$/i.test(k) || /^(DB_USER|POSTGRES_USER|MYSQL_USER|MARIADB_USER)$/i.test(k)) {
              inp.value = d.user || 'root';
            } else if (/_DB_PASSWORD$/i.test(k) || /^(DB_PASSWORD|POSTGRES_PASSWORD|MYSQL_PASSWORD|MYSQL_ROOT_PASSWORD|MARIADB_PASSWORD|MARIADB_ROOT_PASSWORD)$/i.test(k)) {
              inp.value = d.pass || '';
            } else if (/DATABASE_URL/i.test(k)) {
              inp.value = dbUrl;
            }
          });
          if (!envInp) return;
          const injected = [
            `DB_HOST=${internalHost}`,
            `DB_PORT=${dPort}`,
            `DB_USER=${d.user}`,
            `DB_PASSWORD=${d.pass}`,
            `DB_NAME=${dName}`,
            `DATABASE_URL=${dbUrl}`
          ];
          const customPairs = envInp.value.split(',').map(s => s.trim()).filter(s => s && !/^(DB_HOST|DB_PORT|DB_USER|DB_PASSWORD|DB_NAME|DATABASE_URL)=/.test(s));
          envInp.value = [...customPairs, ...injected].join(',');
          const yamlEl = document.getElementById('aiCompose');
          if (yamlEl && yamlEl.value) {
            yamlEl.value = sanitizeComposeNet(yamlEl.value)
              .replace(/([A-Z0-9_]*DB_HOST|POSTGRES_HOST|MYSQL_HOST|MARIADB_HOST)(\s*[:=]\s*["']?)([^\s\n"']*)/g, (_, k, sep) => `${k}${sep}${k.includes('WORDPRESS') ? `${internalHost}:${dPort}` : internalHost}`)
              .replace(/(WORDPRESS_DB_NAME|DB_NAME|POSTGRES_DB|MYSQL_DATABASE|MARIADB_DATABASE)(\s*[:=]\s*["']?)([^\s\n"']*)/g, `$1$2${dName}`)
              .replace(/(WORDPRESS_DB_USER|DB_USER|POSTGRES_USER|MYSQL_USER|MARIADB_USER)(\s*[:=]\s*["']?)([^\s\n"']*)/g, `$1$2${d.user || 'root'}`)
              .replace(/([A-Z0-9_]*DB_PASSWORD|POSTGRES_PASSWORD|MYSQL_PASSWORD|MYSQL_ROOT_PASSWORD|MARIADB_PASSWORD|MARIADB_ROOT_PASSWORD)(\s*[:=]\s*["']?)([^\s\n"']*)/g, `$1$2${d.pass || ''}`)
              .replace(/(DATABASE_URL)(\s*[:=]\s*["']?)([^\s\n"']*)/g, `$1$2${dbUrl}`);
          }
        });
        const requiredEngine = /WORDPRESS_DB_|MYSQL_|MARIADB_/i.test(initialCompose) ? /mysql|maria/i : /POSTGRES_|postgres(?:ql)?:\/\//i.test(initialCompose) ? /postgres/i : null;
        const matchingDb = requiredEngine && dbList.find(d => requiredEngine.test(d.engine || ''));
        const selector = document.getElementById('aiBindDb');
        if (matchingDb) selector.value = matchingDb.id;
        selector.dispatchEvent(new Event('change'));
        document.getElementById('aiVersion')?.addEventListener('change', ev => {
          const ver = versions[Number(ev.target.value) || 0] || firstVer;
          const mode = ver.deploy_mode || 'compose';
          document.getElementById('aiBinaryBox')?.classList.toggle('hidden', mode !== 'binary');
          document.getElementById('aiComposeBox')?.classList.toggle('hidden', mode === 'binary');
          if (ver.start_cmd && document.getElementById('aiStartCmd')) document.getElementById('aiStartCmd').value = ver.start_cmd;
          if (ver.compose !== undefined && document.getElementById('aiCompose')) document.getElementById('aiCompose').value = sanitizeComposeNet(ver.compose || '');
          renderVisualEnv(document.getElementById('aiCompose').value);
          document.getElementById('aiBindDb')?.dispatchEvent(new Event('change'));
        });
        document.getElementById('appInstallForm').addEventListener('submit', async e => {
          e.preventDefault();
          const selVer = versions[Number(document.getElementById('aiVersion')?.value) || 0] || firstVer;
          const nodeIds = Array.from(document.querySelectorAll('#appInstallForm input[name="aiTargetNode"]:checked')).map(el => el.value).filter(Boolean);
          const payload = {
            id: a.id,
            version: selVer.version || 'latest',
            deploy_mode: selVer.deploy_mode || a.deploy_mode || 'compose',
            startCmd: document.getElementById('aiStartCmd')?.value.trim() || '',
            port: Number(document.getElementById('aiPort').value) || 8080,
            username: document.getElementById('aiUser')?.value.trim() || 'admin',
            password: document.getElementById('aiPass')?.value || '',
            dbId: document.getElementById('aiBindDb')?.value || '',
            autoDbName,
            name: document.getElementById('aiName').value.trim(),
            cpus: Number(document.getElementById('aiCpus').value) || 2,
            memoryMib: Number(document.getElementById('aiRam').value) || 1024,
            kind: document.getElementById('aiKind').value,
            env: [
              ...Array.from(document.querySelectorAll('#aiVisualEnvBox [data-venv-key]')).map(el => `${el.dataset.venvKey}=${el.value}`),
              document.getElementById('aiEnv').value.trim()
            ].filter(Boolean).join(','),
            composeYaml: document.getElementById('aiCompose').value,
            nodeIds: nodeIds.length ? nodeIds : undefined
          };
          closeModal();
          const res = await window.runAsyncTask({
            title: `安装应用 · ${a.title || a.id}`,
            url: '/api/v1/appstore',
            method: 'POST',
            body: payload
          });
          await refreshInstances();
          if (res.ok && res.instance) {
            state.computeLeftMode = 'instance';
            state.selectedInstanceId = res.instance.id;
            state.instanceTab = 'ports';
            saveState();
            openHudModule('compute');
          }
        });
      }));
    }

    function renderGitCiModule() {
      const root = document.getElementById('hud-mod-gitci');
      const sub = (state.gitciSubTab === 'komodo' || state.gitciSubTab === 'toml' || !state.gitciSubTab) ? 'stacks' : state.gitciSubTab;
      if (['runtimes', 'images', 'volumes', 'networks'].includes(sub)) {
        state.computeLeftMode = sub;
        if (typeof renderComputeModule === 'function') renderComputeModule(root, sub);
        return;
      }
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">代码与编排 · ${{ stacks: '编排中心 (Compose Stacks)', railpack: 'Git 源码一键部署', repos: '私有仓库 & SSH 密钥', pages: 'Pages 静态托管' }[sub] || '编排中心'}</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">原生 docker-compose 编排 (~/.cyanbox/stacks) · Railpack Git 零配置构建 · Soft-Serve 私有仓 · Pages</p>
          </div>
          <div class="flex items-center gap-2">
            ${sub === 'stacks' ? `<button type="button" id="addComposeStackBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建编排 Stack</button>` : ''}
            ${sub === 'pages' ? `<button type="button" id="createPageBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建静态页面</button>` : ''}
            ${sub === 'repos' ? `<button type="button" id="createGitRepoBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建私有仓库</button>` : ''}
          </div>
        </div>

        ${sub === 'stacks' ? `
          <div id="nativeStacksList" class="grid grid-cols-1 lg:grid-cols-2 gap-3 font-mono text-xs">
            <div style="color: var(--hud-dim);">加载 ~/.cyanbox/stacks ...</div>
          </div>
        ` : sub === 'railpack' ? `
          <form id="railpackDeployForm" class="p-4 border space-y-3 font-mono text-xs max-w-2xl" style="background: var(--hud-panel); border-color: var(--hud-line);">
            <div class="font-bold text-sm" style="color: var(--hud-white);">Railpack Git 源码一键构建并上线</div>
            <p style="color: var(--hud-dim);">自动执行 railpack prepare + docker buildx build (railpack-frontend) 并以 CyanBox 实例运行，日志实时流式回传任务中心。</p>
            <div>
              <label class="block mb-1" style="color: var(--hud-dim);">Git 仓库 URL</label>
              <input id="rpRepoUrl" required placeholder="https://github.com/railwayapp-examples/nodejs-express.git" class="w-full px-3 py-2 border bg-transparent" style="border-color: var(--hud-line-strong); color: var(--hud-white);" />
            </div>
            <div class="grid grid-cols-1 md:grid-cols-3 gap-2">
              <div><label class="block mb-1" style="color: var(--hud-dim);">实例名 (可选)</label><input id="rpName" placeholder="my-git-app" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">分支 (可选)</label><input id="rpBranch" placeholder="main" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
              <div><label class="block mb-1" style="color: var(--hud-dim);">服务端口</label><input id="rpPort" type="number" value="3000" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
            </div>
            <button type="submit" class="px-4 py-2 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">🚀 一键构建并部署</button>
          </form>
        ` : sub === 'repos' ? `
          <div class="space-y-4 font-mono text-xs">
            <div class="p-4 border space-y-3" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-bold text-sm" style="color: var(--hud-white);">Soft-Serve SSH 公钥管理 (无需手动配置 sshd)</span>
                <button type="button" id="copyBashSshBtn" class="px-2.5 py-1 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">复制一键本地注册 Bash 命令</button>
              </div>
              <form id="addGitSshKeyForm" class="flex flex-col md:flex-row gap-2">
                <input id="gitSshKeyInput" required placeholder="粘贴 ssh-ed25519 AAAA... 或 ssh-rsa AAAA..." class="flex-1 px-3 py-1.5 border bg-transparent" style="border-color: var(--hud-line-strong); color: var(--hud-white);" />
                <button type="submit" class="px-4 py-1.5 font-bold shrink-0" style="background: var(--hud-white); color: var(--hud-bg);">添加公钥</button>
              </form>
              <div id="gitSshKeysList" class="space-y-1.5">
                <div style="color: var(--hud-dim);">正在读取已注册 SSH 公钥...</div>
              </div>
            </div>
            <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
              ${state.gitRepos.map(r => `
                <div class="p-4 border space-y-2.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
                  <div class="flex items-center justify-between">
                    <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(r.name)}</span>
                    <span class="px-2 py-0.5 border border-emerald-500/60 text-emerald-400">Soft-Serve</span>
                  </div>
                  <div style="color: var(--hud-dim);">${escapeHtml(r.sshUrl || '')}</div>
                  <div class="flex gap-2 pt-1">
                    <button type="button" data-repo-action="${escapeHtml(r.name)}" class="min-h-[32px] px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">运行 Action</button>
                    <button type="button" data-repo-del="${escapeHtml(r.name)}" class="min-h-[32px] px-3 py-1 border border-rose-500/60 text-rose-400">删除仓库</button>
                  </div>
                </div>
              `).join('')}
            </div>
          </div>
        ` : `
          <div id="pagesListGrid" class="grid grid-cols-1 lg:grid-cols-2 gap-3 font-mono text-xs">
            <div style="color: var(--hud-dim);">加载 CyanBox Pages ...</div>
          </div>
        `}
      `;

      if (sub === 'stacks') {
        apiJson('/api/v1/stacks').then(res => {
          const box = document.getElementById('nativeStacksList');
          if (!box) return;
          const stacks = res.stacks || [];
          box.innerHTML = stacks.length ? stacks.map(st => `
            <div class="p-4 border space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex items-center justify-between">
                <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(st.name)}</span>
                <span class="px-2 py-0.5 border ${st.status === 'running' ? 'border-emerald-500/60 text-emerald-400' : 'border-zinc-700 text-zinc-400'}">${escapeHtml(st.status)}</span>
              </div>
              <div class="text-[11px] truncate" style="color: var(--hud-dim);">${escapeHtml(st.path || '')}</div>
              <div class="text-[11px]" style="color: var(--hud-teal);">${escapeHtml(st.containers || '未运行容器')}</div>
              <div class="flex gap-2 pt-1">
                <button type="button" data-edit-stack="${escapeHtml(st.name)}" class="px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">编辑编排</button>
                <button type="button" data-del-stack="${escapeHtml(st.name)}" class="px-3 py-1 border border-red-500/50 text-red-400">下线删除</button>
              </div>
            </div>
          `).join('') : '<div style="color: var(--hud-dim);">暂无编排 Stack，点击右上角「+ 新建编排 Stack」或从应用商店部署。</div>';

          box.querySelectorAll('[data-edit-stack]').forEach(btn => btn.addEventListener('click', () => {
            if (window.openEditComposeModal) window.openEditComposeModal(btn.dataset.editStack);
          }));
          box.querySelectorAll('[data-del-stack]').forEach(btn => btn.addEventListener('click', async () => {
            if (!confirm(`确认下线并删除编排 ${btn.dataset.delStack} ?`)) return;
            await apiJson(`/api/v1/stacks/${encodeURIComponent(btn.dataset.delStack)}`, { method: 'DELETE' });
            renderGitCiModule();
            await refreshInstances();
          }));
        });
        document.getElementById('addComposeStackBtn')?.addEventListener('click', () => {
          if (window.openEditComposeModal) window.openEditComposeModal('');
        });
      }

      if (sub === 'railpack') {
        document.getElementById('railpackDeployForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const res = await window.runAsyncTask({
            title: 'Railpack Git 源码构建部署',
            url: '/api/v1/git/railpack',
            method: 'POST',
            body: {
              repoUrl: document.getElementById('rpRepoUrl').value.trim(),
              name: document.getElementById('rpName').value.trim(),
              branch: document.getElementById('rpBranch').value.trim(),
              port: Number(document.getElementById('rpPort').value) || 3000
            }
          });
          await refreshInstances();
          if (res.ok) showToast(`Railpack 部署完成: ${res.name || ''}`, 'ok');
        });
      }

      if (sub === 'repos') {
        const loadSshKeys = async () => {
          const box = document.getElementById('gitSshKeysList');
          if (!box) return;
          const res = await apiJson('/api/v1/git/ssh-keys');
          if (!res.ok) {
            box.innerHTML = `<div class="text-rose-400">${escapeHtml(res.error || '读取 SSH 公钥失败')}</div>`;
            return;
          }
          const keys = res.keys || [];
          box.innerHTML = keys.length ? keys.map(k => `
            <div class="p-2 border flex items-center justify-between gap-2" style="border-color: var(--hud-line); background: var(--hud-panel-2);">
              <div class="truncate">
                <span class="px-1.5 py-0.5 border text-[10px] mr-1.5" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(k.type)}</span>
                <span style="color: var(--hud-white);">${escapeHtml(k.preview)}</span>
                ${k.comment ? `<span class="ml-2" style="color: var(--hud-dim);">${escapeHtml(k.comment)}</span>` : ''}
              </div>
              <button type="button" data-del-sshkey="${escapeHtml(k.key)}" class="px-2 py-0.5 border border-rose-500/50 text-rose-400 shrink-0">移除</button>
            </div>
          `).join('') : '<div style="color: var(--hud-dim);">暂无已注册 SSH 公钥，请在上方粘贴或点击一键注册 Bash 命令。</div>';
          box.querySelectorAll('[data-del-sshkey]').forEach(btn => btn.addEventListener('click', async () => {
            const r = await apiJson('/api/v1/git/ssh-keys', {
              method: 'DELETE', headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ publicKey: btn.dataset.delSshkey })
            });
            showToast(r.ok ? 'SSH 公钥已移除' : (r.error || '移除失败'), r.ok ? 'ok' : 'warn');
            loadSshKeys();
          }));
        };
        loadSshKeys();
        document.getElementById('addGitSshKeyForm')?.addEventListener('submit', async e => {
          e.preventDefault();
          const pk = document.getElementById('gitSshKeyInput').value.trim();
          const r = await apiJson('/api/v1/git/ssh-keys', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ publicKey: pk })
          });
          if (r.ok) {
            document.getElementById('gitSshKeyInput').value = '';
            showToast('SSH 公钥已绑定至 Soft-Serve admin', 'ok');
            loadSshKeys();
          } else showToast(r.error || '添加失败', 'warn');
        });
        document.getElementById('copyBashSshBtn')?.addEventListener('click', () => {
          const tok = localStorage.getItem('cyanbox_token') || state.authToken || '';
          const cmd = `PUB=$(cat ~/.ssh/id_ed25519.pub 2>/dev/null || cat ~/.ssh/id_rsa.pub 2>/dev/null || (ssh-keygen -t ed25519 -N "" -f ~/.ssh/id_ed25519 >/dev/null && cat ~/.ssh/id_ed25519.pub)) && curl -fsSL -X POST "${location.origin}/api/v1/git/ssh-keys" -H "Authorization: Bearer ${tok || '<YOUR_TOKEN>'}" -H "Content-Type: application/json" -d "{\\"publicKey\\": \\"$PUB\\"}"`;
          if (typeof copyText === 'function') {
            copyText(cmd, '一键本地生成并注册 SSH 公钥 Bash 命令');
          } else if (navigator.clipboard?.writeText) {
            navigator.clipboard.writeText(cmd).then(() => showToast('已复制一键本地生成并注册 SSH 公钥 Bash 命令', 'ok')).catch(() => {});
          } else {
            const ta = document.createElement('textarea');
            ta.value = cmd; ta.style.position = 'fixed'; ta.style.opacity = '0';
            document.body.appendChild(ta); ta.select();
            try { document.execCommand('copy'); showToast('已复制一键本地生成并注册 SSH 公钥 Bash 命令', 'ok'); } catch (_) {}
            document.body.removeChild(ta);
          }
        });
      }

      if (sub === 'pages') {
        const loadPages = async () => {
          const box = document.getElementById('pagesListGrid');
          if (!box) return;
          const res = await apiJson('/api/v1/pages');
          const pages = res.pages || [];
          box.innerHTML = pages.length ? pages.map(pg => `
            <div class="p-4 border space-y-2.5" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex items-center justify-between">
                <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(pg.title || pg.name)}</span>
                <a href="${escapeHtml(pg.previewUrl)}" target="_blank" rel="noopener" class="px-2 py-0.5 border" style="border-color: var(--hud-teal); color: var(--hud-teal);">打开预览 ↗</a>
              </div>
              <div class="text-[11px]" style="color: var(--hud-dim);">路径: ${escapeHtml(pg.previewUrl)} · 更新: ${escapeHtml((pg.updatedAt || '').slice(0, 19))}</div>
              <div class="flex gap-2 pt-1">
                <button type="button" data-edit-page="${escapeHtml(pg.name)}" class="px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">编辑代码</button>
                <button type="button" data-del-page="${escapeHtml(pg.name)}" class="px-3 py-1 border border-rose-500/50 text-rose-400">删除</button>
              </div>
            </div>
          `).join('') : '<div style="color: var(--hud-dim);">暂无静态页面，点击右上角「+ 新建静态页面」立即创建。</div>';
          box.querySelectorAll('[data-edit-page]').forEach(btn => btn.addEventListener('click', () => {
            const pg = pages.find(p => p.name === btn.dataset.editPage);
            if (!pg) return;
            openModal(`编辑 Page · ${pg.name}`, `
              <form id="editPageForm" class="space-y-2.5 font-mono text-xs">
                <div><label class="block mb-1" style="color: var(--hud-dim);">页面标题</label><input id="epTitle" value="${escapeHtml(pg.title || '')}" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" /></div>
                <div><label class="block mb-1" style="color: var(--hud-dim);">HTML</label><textarea id="epHtml" rows="6" class="w-full p-2 border bg-transparent" style="border-color: var(--hud-line);">${escapeHtml(pg.html || '')}</textarea></div>
                <div><label class="block mb-1" style="color: var(--hud-dim);">CSS</label><textarea id="epCss" rows="4" class="w-full p-2 border bg-transparent" style="border-color: var(--hud-line);">${escapeHtml(pg.css || '')}</textarea></div>
                <div><label class="block mb-1" style="color: var(--hud-dim);">JS</label><textarea id="epJs" rows="4" class="w-full p-2 border bg-transparent" style="border-color: var(--hud-line);">${escapeHtml(pg.js || '')}</textarea></div>
                <div class="flex justify-between items-center pt-1">
                  <a href="${escapeHtml(pg.previewUrl)}" target="_blank" rel="noopener" class="underline" style="color: var(--hud-teal);">新窗口预览 ${escapeHtml(pg.previewUrl)}</a>
                  <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存发布</button>
                </div>
              </form>
            `);
            document.getElementById('editPageForm')?.addEventListener('submit', async e => {
              e.preventDefault();
              const r = await apiJson(`/api/v1/pages/${encodeURIComponent(pg.name)}`, {
                method: 'PUT', headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({
                  title: document.getElementById('epTitle').value,
                  html: document.getElementById('epHtml').value,
                  css: document.getElementById('epCss').value,
                  js: document.getElementById('epJs').value
                })
              });
              if (r.ok) { closeModal(); showToast('页面已更新发布', 'ok'); loadPages(); }
              else showToast(r.error || '保存失败', 'warn');
            });
          }));
          box.querySelectorAll('[data-del-page]').forEach(btn => btn.addEventListener('click', async () => {
            if (!confirm(`确认删除静态页面 ${btn.dataset.delPage} ?`)) return;
            await apiJson(`/api/v1/pages/${encodeURIComponent(btn.dataset.delPage)}`, { method: 'DELETE' });
            loadPages();
          }));
        };
        loadPages();
        document.getElementById('createPageBtn')?.addEventListener('click', async () => {
          const name = prompt('输入页面路径名称 (英文/数字/短横线，如 home)');
          if (!name) return;
          const r = await apiJson('/api/v1/pages', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ name, title: name })
          });
          if (r.ok) { showToast(`Page /_pages/${name} 已创建`, 'ok'); loadPages(); }
          else showToast(r.error || '创建失败', 'warn');
        });
      }

      const createRepoBtn = document.getElementById('createGitRepoBtn');
      if (createRepoBtn) createRepoBtn.addEventListener('click', async () => {
        const name = prompt('私有仓库名称'); if (!name) return;
        const res = await apiJson('/api/v1/git/repos', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, files: [{ path: 'README.md', content: `# ${name}\n` }] }) });
        if (!res.ok) { showToast(res.error || '创建仓库失败', 'warn'); return; }
        const list = await apiJson('/api/v1/git/repos'); if (list.ok) state.gitRepos = list.repos;
        renderGitCiModule();
      });
      root.querySelectorAll('[data-repo-action]').forEach(b => b.addEventListener('click', async () => {
        b.disabled = true; b.textContent = '运行中…';
        const result = await window.runAsyncTask({
          title: `执行 Git Action · ${b.dataset.repoAction}`,
          url: `/api/v1/git/repos/${encodeURIComponent(b.dataset.repoAction)}/actions`,
          method: 'POST',
          body: {}
        });
        if (result.output) window.showAsyncProgress(`Git Action · ${b.dataset.repoAction}`, 100, result.output, true);
        showToast(result.ok ? 'Action 已完成' : (result.error || 'Action 失败'), result.ok ? 'ok' : 'warn');
        b.disabled = false; b.textContent = '运行 Action';
      }));
      root.querySelectorAll('[data-repo-del]').forEach(b => b.addEventListener('click', async () => {
        const rname = b.dataset.repoDel;
        if (!confirm(`确认删除私有仓库 ${rname} ?`)) return;
        const clean = rname.includes('/') ? rname.split('/').pop() : rname;
        const res = await apiJson(`/api/v1/git/repos/${encodeURIComponent(clean)}`, { method: 'DELETE' });
        if (res.ok) {
          showToast(`已删除仓库 ${rname}`, 'ok');
          const list = await apiJson('/api/v1/git/repos');
          if (list.ok) state.gitRepos = list.repos;
          renderGitCiModule();
        } else showToast(res.error || '删除失败', 'warn');
      }));
    }

    window.openEditComposeModal = async function (stackName) {
      let yaml = "services:\n  app:\n    image: traefik/whoami:latest\n    ports:\n      - \"8088:80\"\n";
      let envText = "";
      if (stackName) {
        const res = await apiJson(`/api/v1/stacks/${encodeURIComponent(stackName)}`);
        if (res.ok) {
          yaml = res.composeYaml || yaml;
          envText = res.envText || '';
        }
      }
      openModal(stackName ? `编辑编排 · ${stackName}` : '新建原生 Compose 编排', `
        <form id="editComposeForm" class="space-y-3 font-mono text-xs">
          <div>
            <label class="block mb-1" style="color: var(--hud-dim);">Stack 名称</label>
            <input id="ecName" required value="${escapeHtml(stackName || '')}" ${stackName ? 'readonly' : ''} placeholder="my-stack" class="w-full px-2.5 py-1.5 border bg-transparent" style="border-color: var(--hud-line);" />
          </div>
          <div>
            <label class="block mb-1" style="color: var(--hud-dim);">docker-compose.yml</label>
            <textarea id="ecYaml" rows="12" class="w-full p-2.5 border bg-transparent font-mono text-xs" style="border-color: var(--hud-line);">${escapeHtml(yaml)}</textarea>
          </div>
          <div>
            <label class="block mb-1" style="color: var(--hud-dim);">.env 环境变量</label>
            <textarea id="ecEnv" rows="4" class="w-full p-2.5 border bg-transparent font-mono text-xs" style="border-color: var(--hud-line);">${escapeHtml(envText)}</textarea>
          </div>
          <div class="flex justify-end gap-2">
            <button type="button" onclick="document.getElementById('modalCloseBtn').click()" class="px-3 py-1.5 border" style="border-color: var(--hud-line);">取消</button>
            <button type="submit" class="px-4 py-1.5 font-bold" style="background: var(--hud-white); color: var(--hud-bg);">保存并重新部署 (up -d)</button>
          </div>
        </form>
      `);
      document.getElementById('editComposeForm')?.addEventListener('submit', async e => {
        e.preventDefault();
        const nm = document.getElementById('ecName').value.trim();
        const cYaml = document.getElementById('ecYaml').value;
        const cEnv = document.getElementById('ecEnv').value;
        closeModal();
        await window.runAsyncTask({
          title: `部署编排 · ${nm}`,
          url: '/api/v1/stacks',
          method: 'POST',
          body: { name: nm, composeYaml: cYaml, envText: cEnv }
        });
        await refreshInstances();
        if (state.hudModule === 'gitci') renderGitCiModule();
      });
    };

    function openWorkerMonacoModal(wk) {
      const ov = document.createElement('div');
      ov.className = 'fixed inset-0 z-[95] bg-black/75 flex items-center justify-center p-4';
      ov.innerHTML = `
        <div class="w-full max-w-4xl h-[80vh] border flex flex-col font-mono text-xs shadow-2xl"
          style="background: var(--hud-panel); border-color: var(--hud-line-strong); color: var(--hud-text);">
          <div class="px-4 py-2.5 border-b flex items-center justify-between gap-2" style="border-color: var(--hud-line);">
            <div class="font-bold" style="color: var(--hud-white);">Monaco Worker 编辑器 · ${escapeHtml(wk.name)}</div>
            <div class="flex items-center gap-2">
              <button type="button" id="wkMonacoSave" class="px-3 py-1 font-bold" style="background: var(--hud-teal); color: #05080b;">保存并热部署</button>
              <button type="button" id="wkMonacoBack" class="px-3 py-1 border" style="border-color: var(--hud-line-strong); color: var(--hud-white);">返回</button>
            </div>
          </div>
          <div id="wkMonacoHost" class="flex-1 w-full relative overflow-hidden">
            <textarea id="wkMonacoFallback" class="w-full h-full p-3 bg-transparent font-mono text-xs focus:outline-none resize-none" style="color: var(--hud-white);">${escapeHtml(wk.code || '')}</textarea>
          </div>
        </div>
      `;
      document.body.appendChild(ov);
      let editor = null;
      const getVal = () => editor ? editor.getValue() : (ov.querySelector('#wkMonacoFallback')?.value || '');
      if (window.loadMonaco && typeof window.loadMonaco === 'function') {
        window.loadMonaco().then(monaco => {
          const host = ov.querySelector('#wkMonacoHost');
          if (!host || !monaco) return;
          host.innerHTML = '';
          editor = monaco.editor.create(host, {
            value: wk.code || '',
            language: 'javascript',
            theme: document.getElementById('view-hud')?.classList.contains('theme-light') ? 'vs' : 'vs-dark',
            automaticLayout: true,
            minimap: { enabled: false },
            fontSize: 13
          });
        }).catch(() => {});
      }
      const closeModal = () => { if (editor) editor.dispose(); ov.remove(); };
      ov.querySelector('#wkMonacoBack').addEventListener('click', closeModal);
      ov.querySelector('#wkMonacoSave').addEventListener('click', async () => {
        wk.code = getVal();
        const res = await window.runAsyncTask({
          title: `部署 workerd · ${wk.name}`,
          url: '/api/v1/workers',
          method: 'POST',
          body: { name: wk.name, route: wk.route, kv: wk.kv, doBind: wk.doBind, code: wk.code }
        });
        if (res.ok) {
          closeModal();
          await hydrateBackendState();
          renderWorkersModule();
        }
      });
    }

    function renderWorkersModule() {
      const root = document.getElementById('hud-mod-workers');
      root.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--hud-line);">
          <div>
            <h2 class="font-display text-lg font-bold" style="color: var(--hud-white);">边缘函数与静态 Pages</h2>
            <p class="font-mono text-xs mt-0.5" style="color: var(--hud-dim);">workerd V8 隔离沙盒 · D1 SQLite / R2 本地或 S3 / DB 环境变量绑定</p>
          </div>
          <div class="flex gap-2">
            <button type="button" id="addPageInEdgeBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs border" style="border-color: var(--hud-teal); color: var(--hud-teal);">+ 新建 Page</button>
            <button type="button" id="addWorkerBtn" class="min-h-[34px] px-3 py-1 font-mono text-xs font-bold" style="background: var(--hud-white); color: var(--hud-bg);">+ 新建 Worker</button>
          </div>
        </div>
        <div class="p-3 border font-mono text-xs space-y-2" style="background: var(--hud-panel); border-color: var(--hud-line);">
          <div class="flex items-center justify-between">
            <span class="font-bold" style="color: var(--hud-white);">Pages 静态托管 (/_pages/&lt;name&gt;)</span>
            <span style="color: var(--hud-dim);">绑定: D1 SQLite · R2 (Local/S3) · DB ENV</span>
          </div>
          <div id="edgePagesListGrid" class="grid grid-cols-1 lg:grid-cols-2 gap-2">
            <div style="color: var(--hud-dim);">加载 CyanBox Pages ...</div>
          </div>
        </div>
        <div class="space-y-4">
          ${state.workers.map((w, idx) => `
            <div class="p-4 border space-y-3" style="background: var(--hud-panel); border-color: var(--hud-line);">
              <div class="flex flex-wrap items-center justify-between gap-2 font-mono text-xs">
                <div class="flex items-center gap-2 flex-wrap">
                  <span class="font-bold text-sm" style="color: var(--hud-white);">${escapeHtml(w.name)}</span>
                  <span class="px-1.5 py-0.5 border" style="border-color: var(--hud-line); color: var(--hud-teal);">${escapeHtml(w.type || 'workerd')}</span>
                  <span class="px-1.5 py-0.5 border border-emerald-500/40 text-emerald-400">运行中</span>
                  <span id="wk-lat-${idx}" class="px-1.5 py-0.5 border tabular-nums" style="border-color: var(--hud-line); color: var(--hud-teal);">${safeNum(w.avgMs, 0).toFixed(1)} ms</span>
                </div>
                <div style="color: var(--hud-dim);">路由: ${escapeHtml(w.route)} · KV: ${escapeHtml(w.kv)} · DO: ${escapeHtml(w.doBind)}</div>
              </div>
              <pre class="p-3 border font-mono text-xs overflow-x-auto max-h-28" style="border-color: var(--hud-line); background: var(--hud-bg); color: var(--hud-text);">${escapeHtml(w.code)}</pre>
              <div class="flex flex-wrap gap-2">
                <button type="button" data-edit-wk="${idx}" class="min-h-[32px] px-3 py-1 border font-mono text-xs" style="border-color: var(--hud-line-strong); color: var(--hud-white);">编辑代码 (Monaco)</button>
                <button type="button" data-deploy-wk="${idx}" class="min-h-[32px] px-3 py-1 border font-mono text-xs" style="border-color: var(--hud-line); color: var(--hud-white);">热部署至 workerd</button>
                <button type="button" data-invoke-wk="${idx}" class="min-h-[32px] px-3 py-1 border font-mono text-xs" style="border-color: var(--hud-line); color: var(--hud-teal);">HTTP 调用测试</button>
                <button type="button" data-del-wk="${escapeHtml(w.id || w.name)}" class="min-h-[32px] px-3 py-1 border border-rose-500/50 text-rose-400 font-mono text-xs ml-auto">删除</button>
              </div>
            </div>
          `).join('')}
        </div>
      `;
      const loadEdgePages = async () => {
        const box = document.getElementById('edgePagesListGrid');
        if (!box) return;
        const res = await apiJson('/api/v1/pages');
        const pages = res.pages || [];
        box.innerHTML = pages.length ? pages.map(p => `
          <div class="p-2.5 border flex items-center justify-between gap-2" style="background: var(--hud-panel-2); border-color: var(--hud-line);">
            <div class="min-w-0">
              <div class="font-bold truncate" style="color: var(--hud-white);">${escapeHtml(p.title || p.name)}</div>
              <a href="/_pages/${encodeURIComponent(p.name)}/" target="_blank" rel="noopener" class="underline text-[11px]" style="color: var(--hud-teal);">/_pages/${escapeHtml(p.name)}/</a>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button type="button" data-edit-edge-page="${escapeHtml(p.name)}" class="px-2 py-0.5 border text-[10px]" style="border-color: var(--hud-line-strong); color: var(--hud-white);">编辑代码 (Monaco)</button>
              <button type="button" data-del-edge-page="${escapeHtml(p.name)}" class="px-2 py-0.5 border border-rose-500/60 text-rose-400 text-[10px]">删除</button>
            </div>
          </div>
        `).join('') : '<div style="color:var(--hud-dim);">暂无静态页面</div>';
        box.querySelectorAll('[data-edit-edge-page]').forEach(btn => btn.addEventListener('click', () => {
          const pname = btn.dataset.editEdgePage;
          const pg = pages.find(x => x.name === pname);
          if (!pg) return;
          openModal(`编辑静态页面 · ${pname}`, `
            <form id="editEdgePageForm" class="space-y-3 font-mono text-xs">
              <input id="epTitle" value="${escapeHtml(pg.title || pname)}" placeholder="页面标题" class="w-full px-2.5 py-1.5 border bg-black text-white" />
              <div id="monacoFileMount" class="w-full h-56 border border-zinc-700 bg-black"></div>
              <textarea id="epHtml" rows="6" class="w-full px-2.5 py-1.5 border bg-black text-white hidden">${escapeHtml(pg.html || '')}</textarea>
              <div class="flex justify-end gap-2">
                <button type="submit" class="px-4 py-1.5 bg-white text-black font-bold">保存并发布</button>
              </div>
            </form>
          `);
          let ed = null;
          if (window.monaco?.editor) {
            ed = window.monaco.editor.create(document.getElementById('monacoFileMount'), {
              value: pg.html || '', language: 'html', theme: 'vs-dark', automaticLayout: true
            });
          } else {
            const ta = document.getElementById('epHtml');
            ta.classList.remove('hidden');
            document.getElementById('monacoFileMount').classList.add('hidden');
          }
          document.getElementById('editEdgePageForm')?.addEventListener('submit', async e => {
            e.preventDefault();
            const htmlVal = ed ? ed.getValue() : document.getElementById('epHtml').value;
            const r = await apiJson(`/api/v1/pages/${encodeURIComponent(pname)}`, {
              method: 'PUT', headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ title: document.getElementById('epTitle').value, html: htmlVal, css: pg.css || '', js: pg.js || '' })
            });
            if (r.ok) { closeModal(); showToast('页面已更新发布', 'ok'); loadEdgePages(); }
            else showToast(r.error || '保存失败', 'warn');
          });
        }));
        box.querySelectorAll('[data-del-edge-page]').forEach(btn => btn.addEventListener('click', async () => {
          await apiJson(`/api/v1/pages/${encodeURIComponent(btn.dataset.delEdgePage)}`, { method: 'DELETE' });
          loadEdgePages();
        }));
      };
      loadEdgePages();
      document.getElementById('addPageInEdgeBtn')?.addEventListener('click', async () => {
        const name = prompt('输入静态页面路径名称 (英文/数字/短横线)');
        if (!name) return;
        const r = await apiJson('/api/v1/pages', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, title: name }) });
        if (r.ok) { showToast(`Page /_pages/${name} 已创建`, 'ok'); loadEdgePages(); }
        else showToast(r.error || '创建失败', 'warn');
      });
      root.querySelectorAll('[data-edit-wk]').forEach(b => b.addEventListener('click', () => {
        const wk = state.workers[Number(b.dataset.editWk)];
        if (wk) openWorkerMonacoModal(wk);
      }));
      root.querySelectorAll('[data-deploy-wk]').forEach(b => b.addEventListener('click', async () => {
        const wk = state.workers[Number(b.dataset.deployWk)];
        if (!wk) return;
        const res = await window.runAsyncTask({
          title: `部署 workerd · ${wk.name}`,
          url: '/api/v1/workers',
          method: 'POST',
          body: { name: wk.name, route: wk.route, kv: wk.kv, doBind: wk.doBind, code: wk.code }
        });
        if (res.ok) { await hydrateBackendState(); renderWorkersModule(); }
      }));
      root.querySelectorAll('[data-invoke-wk]').forEach(b => b.addEventListener('click', async () => {
        const idx = Number(b.dataset.invokeWk);
        const wk = state.workers[idx];
        if (!wk) return;
        const t0 = performance.now();
        const res = await fetch('/api/v1/workers/' + encodeURIComponent(wk.name) + '/invoke');
        const elapsed = performance.now() - t0;
        wk.avgMs = Number(elapsed.toFixed(1));
        const latEl = document.getElementById(`wk-lat-${idx}`);
        if (latEl) latEl.textContent = `${wk.avgMs.toFixed(1)} ms`;
        const txt = await res.text();
        showToast(`HTTP ${res.status} (${wk.avgMs} ms): ${txt.slice(0, 60)}`, res.ok ? 'ok' : 'warn');
      }));
      root.querySelectorAll('[data-del-wk]').forEach(b => b.addEventListener('click', async () => {
        const res = await apiJson('/api/v1/workers?id=' + encodeURIComponent(b.dataset.delWk), { method: 'DELETE' });
        if (res.ok) {
          showToast('Worker 已删除', 'ok');
          await hydrateBackendState();
          renderWorkersModule();
        } else {
          showToast(res.error || '删除失败', 'warn');
        }
      }));
      document.getElementById('addWorkerBtn').addEventListener('click', async () => {
        const n = state.workers.length + 1;
        const res = await apiJson('/api/v1/workers', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ name: `edge-fn-0${n}`, route: `fn${n}.bobocloud.net/*`, kv: 'KV_DEFAULT', doBind: 'SessionDO', code: 'export default { fetch() { return new Response("CyanBox workerd OK"); } };' })
        });
        if (res.ok) { await hydrateBackendState(); renderWorkersModule(); }
      });
    }
