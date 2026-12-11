    /* ---------------------------------------------------------------
       5. VIEW 1: ZERO-LOGIN STOREFRONT (APPLY / RETRY / APPROVE / MD)
       --------------------------------------------------------------- */
    const INSTALL_CMDS = {
      linux: 'curl -fsSL https://get.cyanbox.cloud/install.sh | sudo bash -s -- --mode=dual --wuyuan-port=19527',
      windows: 'irm https://get.cyanbox.cloud/install.ps1 | iex; Install-CyanBox -GatewayPort 19527'
    };
    document.querySelectorAll('.install-os-btn').forEach(btn => {
      btn.addEventListener('click', () => {
        const os = btn.dataset.installOs;
        document.getElementById('installCommandText').textContent = INSTALL_CMDS[os];
        document.querySelectorAll('.install-os-btn').forEach(b => {
          const active = b.dataset.installOs === os;
          b.className = `install-os-btn min-h-[34px] px-3 py-1 text-xs font-mono whitespace-nowrap ${active ? 'bg-white text-black' : 'text-zinc-400 hover:text-white'}`;
        });
      });
    });
    document.getElementById('copyInstallBtn').addEventListener('click', () => {
      window.copyText(document.getElementById('installCommandText').textContent.trim(), '命令');
    });

    function renderStorePlans() {
      const grid = document.getElementById('storePlansGrid');
      const safehouseBar = `
        <div class="col-span-full border border-zinc-800 bg-[#0C0D11] p-4 flex flex-wrap items-center justify-between gap-3">
          <div class="font-display text-base font-bold text-white">一键试用</div>
          <div class="flex flex-wrap gap-2 font-mono text-xs">
            <button type="button" data-safehouse="browser" class="px-3 py-2 bg-white text-black font-bold">一键安全浏览器</button>
            <button type="button" data-safehouse="dwm" class="px-3 py-2 border border-zinc-600 text-white">一键云桌面</button>
            <button type="button" data-safehouse="redroid" class="px-3 py-2 border border-zinc-600 text-white">一键云手机</button>
          </div>
        </div>
      `;
      const calcFormHtml = `
        <div id="publicOrderWizard" class="col-span-full border border-zinc-800 bg-[#0C0D11] p-5 space-y-4">
          <div id="sfStep1">
            <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
              <h3 class="font-display text-base font-bold text-white">自定义规格</h3>
              <div class="font-mono text-right">
                <span id="calcPriceVal" class="text-xl font-extrabold text-sky-400">¥70 / 月</span>
              </div>
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 font-mono text-xs mb-3">
              <label class="block text-zinc-400">vCPU 核数
                <select id="calcCpu" class="mt-1 w-full px-2.5 py-2 bg-zinc-950 border border-zinc-800 text-white">
                  <option value="1">1 核</option><option value="2" selected>2 核</option><option value="4">4 核</option><option value="8">8 核</option>
                </select>
              </label>
              <label class="block text-zinc-400">内存 (GiB)
                <select id="calcRam" class="mt-1 w-full px-2.5 py-2 bg-zinc-950 border border-zinc-800 text-white">
                  <option value="1">1 GiB</option><option value="2" selected>2 GiB</option><option value="4">4 GiB</option><option value="8">8 GiB</option>
                </select>
              </label>
              <label class="block text-zinc-400">系统盘 (GiB)
                <input id="calcDisk" type="number" min="10" max="500" value="20" class="mt-1 w-full px-2.5 py-2 bg-zinc-950 border border-zinc-800 text-white" />
              </label>
              <label class="block text-zinc-400">公网带宽 (Mbps)
                <input id="calcBw" type="number" min="1" max="200" value="3" class="mt-1 w-full px-2.5 py-2 bg-zinc-950 border border-zinc-800 text-white" />
              </label>
            </div>
            <div class="flex flex-wrap items-center justify-between gap-3 font-mono text-xs">
              <div class="flex items-center gap-2">
                <input id="sfRedeemInp" placeholder="优惠券 / 兑换码" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-white w-48" />
                <button type="button" id="sfRedeemBtn" class="px-4 py-2 border border-zinc-600 text-white hover:border-white">核销优惠券</button>
              </div>
              <button type="button" id="sfPrepayBtn" class="px-5 py-2 bg-white text-black font-bold hover:bg-zinc-200">立即购买 / 扫码支付</button>
            </div>
          </div>

          <div id="sfStep2" class="hidden flex flex-col items-center justify-center py-4 space-y-3">
            <img src="/assets/alipay-qr.jpg" alt="Alipay QR" class="w-56 h-56 object-contain border border-zinc-700 bg-white" />
            <div id="sfPayAmountText" class="font-mono text-2xl font-extrabold text-sky-400">¥0</div>
          </div>

          <form id="sfStep3Form" class="hidden space-y-3 font-mono text-xs">
            <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-3">
              <input id="sfCfgPrefix" required placeholder="子域名前缀 prefix" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-white" />
              <input id="sfCfgName" required placeholder="名称/组织 name" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-white" />
              <input id="sfCfgContact" required type="email" placeholder="接收邮箱 contact" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-white" />
              <input id="sfCfgPurpose" required placeholder="用途 purpose" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-white" />
            </div>
            <div class="flex justify-end">
              <button type="submit" class="px-5 py-2 bg-white text-black font-bold hover:bg-zinc-200">提交配置并发送审批</button>
            </div>
          </form>
        </div>
      `;
      grid.innerHTML = safehouseBar + STORE_PLANS.map(p => `
        <div class="border border-zinc-800 bg-[#0C0D11] p-6 flex flex-col justify-between hover:border-zinc-500 transition-colors">
          <div>
            <div class="flex items-baseline justify-between gap-2 mb-2">
              <h3 class="font-display text-lg font-bold text-white">${escapeHtml(p.name)}</h3>
              <span class="font-mono text-xl font-extrabold text-sky-400 tabular-nums">${p.price}</span>
            </div>
            <div class="font-mono text-xs text-sky-400 py-2 px-3 bg-zinc-950 border border-zinc-800/80 mb-3 tabular-nums">
              ${escapeHtml(p.spec)}
            </div>
            <p class="text-sm text-zinc-400 leading-relaxed mb-5">${escapeHtml(p.desc)}</p>
          </div>
          <button type="button" data-plan-id="${p.id}" data-plan-price="${escapeHtml(p.price)}"
            class="open-apply-btn min-h-[44px] w-full bg-white text-black font-bold text-sm hover:bg-zinc-200 transition-colors flex items-center justify-center gap-2">
            <span>立即购买</span>
          </button>
        </div>
      `).join('') + calcFormHtml;

      grid.querySelectorAll('[data-safehouse]').forEach(btn => btn.addEventListener('click', async () => {
        btn.disabled = true;
        const orig = btn.textContent;
        btn.textContent = '拉起中...';
        try {
          const r = await fetch('/api/v1/safehouse/launch', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ mode: btn.dataset.safehouse })
          });
          const d = await r.json();
          if (d.ok && d.vncUrl) {
            showToast(`安全屋 ${d.instance?.name || ''} 已就绪，正在打开 noVNC`, 'ok');
            window.open(d.vncUrl, '_blank', 'noopener');
          } else showToast(d.error || '拉起安全屋失败', 'warn');
        } catch (e) { showToast('安全屋请求失败', 'warn'); }
        btn.disabled = false;
        btn.textContent = orig;
      }));

      let sfPaymentId = null, sfRedeemedCode = null, sfPayTimer = null;
      const calcPriceYuan = () => {
        const cpu = Number(document.getElementById('calcCpu')?.value || 2);
        const ram = Number(document.getElementById('calcRam')?.value || 2);
        const disk = Number(document.getElementById('calcDisk')?.value || 20);
        const bw = Number(document.getElementById('calcBw')?.value || 3);
        return Math.round(cpu * 12 + ram * 7.5 + disk * 0.18 + (bw <= 5 ? bw * 11.5 : 5 * 11.5 + (bw - 5) * 40));
      };
      const updateCalcPrice = () => {
        const pv = document.getElementById('calcPriceVal');
        if (pv) pv.textContent = `¥${calcPriceYuan()} / 月`;
      };
      const showSfStep = step => {
        document.getElementById('sfStep1')?.classList.toggle('hidden', step !== 1);
        document.getElementById('sfStep2')?.classList.toggle('hidden', step !== 2);
        document.getElementById('sfStep3Form')?.classList.toggle('hidden', step !== 3);
      };
      ['calcCpu', 'calcRam', 'calcDisk', 'calcBw'].forEach(id => document.getElementById(id)?.addEventListener('input', updateCalcPrice));
      updateCalcPrice();

      document.getElementById('sfRedeemBtn')?.addEventListener('click', async () => {
        const code = document.getElementById('sfRedeemInp')?.value.trim();
        if (!code) { showToast('请输入兑换码', 'warn'); return; }
        const r = await apiJson('/api/v1/storefront/redeem', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ redeemCode: code })
        });
        if (r.ok && r.valid) {
          sfRedeemedCode = code;
          sfPaymentId = null;
          showSfStep(3);
          showToast('优惠券核销成功', 'ok');
        } else showToast(r.error || '兑换码无效', 'warn');
      });

      document.getElementById('sfPrepayBtn')?.addEventListener('click', async () => {
        const cpu = Number(document.getElementById('calcCpu')?.value || 2);
        const ram = Number(document.getElementById('calcRam')?.value || 2);
        const disk = Number(document.getElementById('calcDisk')?.value || 20);
        const bw = Number(document.getElementById('calcBw')?.value || 3);
        const r = await apiJson('/api/v1/storefront/prepay', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ cpus: cpu, memoryMib: ram * 1024, diskMib: disk * 1024, bandwidthMbps: bw, amountYuan: calcPriceYuan() })
        });
        if (!r.ok || !r.paymentId) { showToast(r.error || '创建支付单失败', 'warn'); return; }
        sfPaymentId = r.paymentId;
        sfRedeemedCode = null;
        document.getElementById('sfPayAmountText').textContent = `¥${r.amountYuan}`;
        showSfStep(2);
        if (sfPayTimer) clearInterval(sfPayTimer);
        sfPayTimer = setInterval(async () => {
          if (!sfPaymentId) return;
          const st = await apiJson(`/api/v1/storefront/payment-status?paymentId=${encodeURIComponent(sfPaymentId)}`);
          if (st.ok && st.status === 'PAID') {
            clearInterval(sfPayTimer); sfPayTimer = null;
            showSfStep(3);
            showToast('收款已确认，请填写实例配置', 'ok');
          }
        }, 2500);
      });

      document.getElementById('sfStep3Form')?.addEventListener('submit', async e => {
        e.preventDefault();
        const prefix = document.getElementById('sfCfgPrefix')?.value.trim().toLowerCase();
        const name = document.getElementById('sfCfgName')?.value.trim();
        const contact = document.getElementById('sfCfgContact')?.value.trim();
        const purpose = document.getElementById('sfCfgPurpose')?.value.trim();
        const r = await apiJson('/api/v1/storefront/apply', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            planId: 'p-std',
            prefix, name, contact, purpose,
            disclaimerAccepted: true,
            paymentId: sfPaymentId || undefined,
            redeemCode: sfRedeemedCode || undefined
          })
        });
        if (!r.ok) { showToast(r.error || '提交失败', 'warn'); return; }
        localStorage.setItem(OWNER_KEY, JSON.stringify({ id: r.id, ownerToken: r.ownerToken }));
        state.storefrontApp = {
          id: r.id, planId: 'p-std', status: r.status, subdomain: r.subdomain, ownerToken: r.ownerToken
        };
        saveState();
        renderStorefrontState();
        showToast('申请已提交，等待管理员邮件审批', 'ok');
      });

      grid.querySelectorAll('.open-apply-btn').forEach(btn => {
        btn.addEventListener('click', async () => {
          const plan = STORE_PLANS.find(x => x.id === btn.dataset.planId);
          if (!plan) return;
          state.selectedApplyPlanId = plan.id;
          const baseYuan = Math.max(1, Math.round(parseFloat(String(plan.price || '20').replace(/[^0-9.]/g, '')) || 20));
          const r = await apiJson('/api/v1/storefront/prepay', {
            method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ planId: plan.id, amountYuan: baseYuan })
          });
          if (!r.ok || !r.paymentId) { showToast(r.error || '创建支付单失败', 'warn'); return; }
          sfPaymentId = r.paymentId;
          sfRedeemedCode = null;
          document.getElementById('sfPayAmountText').textContent = `¥${r.amountYuan}`;
          showSfStep(2);
          document.getElementById('publicOrderWizard')?.scrollIntoView({ behavior: 'smooth', block: 'center' });
          if (sfPayTimer) clearInterval(sfPayTimer);
          sfPayTimer = setInterval(async () => {
            if (!sfPaymentId) return;
            const st = await apiJson(`/api/v1/storefront/payment-status?paymentId=${encodeURIComponent(sfPaymentId)}`);
            if (st.ok && st.status === 'PAID') {
              clearInterval(sfPayTimer); sfPayTimer = null;
              showSfStep(3);
              showToast('收款已确认，请填写实例配置', 'ok');
            }
          }, 2500);
        });
      });
    }

    document.getElementById('closeApplyDrawer').addEventListener('click', () => {
      document.getElementById('storeApplyDrawer').classList.add('hidden');
    });

    if (!document.getElementById('applyRedeemCode')) {
      const f = document.getElementById('storeApplyForm');
      if (f) {
        const div = document.createElement('div');
        div.className = 'grid grid-cols-1 md:grid-cols-2 gap-2';
        div.innerHTML = `
          <input id="applyRedeemCode" placeholder="兑换码 (可选，如 CB-XXXX 直通试用)" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-xs font-mono text-white" />
          <select id="applyPayMode" class="px-3 py-2 bg-zinc-950 border border-zinc-800 text-xs font-mono text-white">
            <option value="trial">0元试用 / 兑换码</option>
            <option value="alipay">支付宝个人码 (防碰撞分角金额)</option>
          </select>
        `;
        f.insertBefore(div, f.querySelector('button[type="submit"]')?.parentElement || f.lastElementChild);
      }
    }

    document.getElementById('storeApplyForm').addEventListener('submit', async e => {
      e.preventDefault();
      const planId = state.selectedApplyPlanId || 'p-lite';
      const prefix = document.getElementById('applyPrefix').value.trim().toLowerCase();
      const name = document.getElementById('applyName').value.trim();
      const contact = document.getElementById('applyContact').value.trim();
      const purpose = document.getElementById('applyPurpose').value.trim();
      const disclaimerAccepted = document.getElementById('applyDisclaimer').checked;
      const redeemCode = document.getElementById('applyRedeemCode')?.value.trim() || '';
      const payMode = document.getElementById('applyPayMode')?.value || 'trial';

      try {
        const res = await fetch('/api/v1/storefront/apply', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ planId, prefix, name, contact, purpose, disclaimerAccepted, redeemCode: redeemCode || undefined, payMode })
        });
        const data = await res.json();
        if (!res.ok || !data.ok) { showToast(data.error || '提交失败', 'warn'); return; }
        localStorage.setItem(OWNER_KEY, JSON.stringify({ id: data.id, ownerToken: data.ownerToken }));
        state.storefrontApp = {
          id: data.id, planId, status: data.status, subdomain: data.subdomain,
          ownerToken: data.ownerToken, approvalPath: data.approvalPath
        };
        saveState();
        document.getElementById('storeApplyDrawer').classList.add('hidden');
        renderStorefrontState();
        notifyEvent('申请', `实例申请 ${data.subdomain} 已转入审批 (REVIEW)`, 'ok');
      } catch (err) {
        if (location.pathname.startsWith('/idc')) {
          state.storefrontApp = {
            id: 'preview-' + Date.now().toString(36), status: 'ACTIVE',
            subdomain: `${prefix}-cyanbox.3417087.xyz`, ownerToken: 'preview-token',
            planId: plan_id, planName: plan.name, spec: plan.spec,
            sshCmd: `ssh root@${prefix}-cyanbox.3417087.xyz`,
            username: 'root', password: 'Preview#Password', wuyuanUrl: `https://${prefix}-cyanbox.3417087.xyz`,
            sgRules: [{ id: 'sg-1', port: '22/TCP', cidr: '0.0.0.0/0', action: 'ALLOW' }]
          };
          document.getElementById('storeApplyDrawer').classList.add('hidden');
          renderStorefrontState();
          showToast('静态展示预览：已生成示例交付卡片', 'ok');
          return;
        }
        showToast('网络请求异常，请确认服务已启动', 'warn');
      }
    });

    document.getElementById('retryMailBtn').addEventListener('click', async () => {
      const app = state.storefrontApp;
      if (!app) return;
      try {
        const res = await fetch('/api/v1/storefront/retry', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'Authorization': `Bearer ${app.ownerToken}` },
          body: JSON.stringify({ id: app.id, ownerToken: app.ownerToken })
        });
        const data = await res.json();
        if (data.ok) showToast('已重发审批邮件至 admin@3417087.xyz', 'ok');
      } catch (e) { showToast('重发邮件失败', 'warn'); }
    });

    async function pollStorefrontStatus() {
      const app = state.storefrontApp;
      if (!app) return;
      try {
        const res = await fetch(`/api/v1/storefront/status?id=${encodeURIComponent(app.id)}&token=${encodeURIComponent(app.ownerToken)}`);
        const data = await res.json();
        if (data.ok && data.instance) {
          state.storefrontApp = Object.assign({}, app, data.instance);
          if (data.instance.status === 'ACTIVE' && !state.instances.some(i => i.id === data.instance.id)) {
            const newInst = {
              id: data.instance.id, name: data.instance.subdomain.split('.')[0], kind: 'microvm',
              image: 'cyanbox/storefront-node:latest', vcpu: 2, ramGiB: 2, cowGiB: 8, cowUsed: 1.2,
              status: 'running', ip: '10.16.9.88', primaryPort: 8080,
              ports: [{ port: 8080, proto: 'http', loopback: '127.0.0.1:18080', source: '模板 ports', label: 'Web', online: true, policy: 'public', subdomain: data.instance.subdomain }],
              snapshots: ['snap-init']
            };
            state.instances.unshift(newInst);
            discoverInstancePorts(newInst);
          }
          saveState();
          renderStorefrontState();
        }
      } catch (e) {}
    }

    document.getElementById('pollStatusBtn').addEventListener('click', async () => {
      await pollStorefrontStatus();
      showToast('已同步最新审批状态', 'info');
    });

    document.getElementById('downloadMdBtn').addEventListener('click', () => {
      const app = state.storefrontApp;
      if (!app) return;
      window.location.href = `/api/v1/storefront/instances/${encodeURIComponent(app.id)}/markdown?token=${encodeURIComponent(app.ownerToken)}`;
      showToast('正在下载配置文档 (.md)', 'ok');
    });

    function renderStorefrontState() {
      const reviewCard = document.getElementById('storeReviewCard');
      const delivCard = document.getElementById('provisionedDeliveryArea');
      const app = state.storefrontApp;
      if (!app) { reviewCard.classList.add('hidden'); delivCard.classList.add('hidden'); return; }

      if (app.status !== 'ACTIVE') {
        reviewCard.classList.remove('hidden');
        delivCard.classList.add('hidden');
        document.getElementById('reviewStatusBadge').textContent = app.status;
        document.getElementById('reviewTitle').textContent = `${app.subdomain}`;
        document.getElementById('reviewAppId').textContent = app.id;
      } else {
        reviewCard.classList.add('hidden');
        delivCard.classList.remove('hidden');
        document.getElementById('delivTitle').textContent = `${app.subdomain} · ${app.planName || ''} (${app.spec || ''})`;
        document.getElementById('delivSsh').textContent = app.sshCmd;
        document.getElementById('delivUser').textContent = app.username;
        document.getElementById('delivPass').textContent = app.password;
        document.getElementById('delivEndpoint').textContent = app.wuyuanUrl;
        const rules = app.sgRules || [];
        document.getElementById('delivSgCount').textContent = `共 ${rules.length} 条`;

        const tbody = document.getElementById('delivSgTableBody');
        tbody.innerHTML = rules.map(r => `
          <tr>
            <td class="py-2 pr-2 text-zinc-100">${escapeHtml(r.port)}</td>
            <td class="py-2 pr-2 text-zinc-300">${escapeHtml(r.cidr)}</td>
            <td class="py-2 pr-2">
              <button type="button" data-sg-toggle="${r.id}" class="px-1.5 py-0.5 border text-[11px] ${r.action === 'ALLOW' ? 'border-emerald-500/60 text-emerald-400' : 'border-red-500/60 text-red-400'}">${r.action}</button>
            </td>
            <td class="py-2 text-right">
              <button type="button" data-sg-del="${r.id}" class="text-zinc-500 hover:text-red-400 px-1.5 py-0.5">删除</button>
            </td>
          </tr>
        `).join('');

        tbody.querySelectorAll('[data-sg-toggle]').forEach(b => b.addEventListener('click', async () => {
          const rule = app.sgRules.find(x => x.id === b.dataset.sgToggle);
          if (rule) { rule.action = rule.action === 'ALLOW' ? 'DENY' : 'ALLOW'; await syncSgToServer(); }
        }));
        tbody.querySelectorAll('[data-sg-del]').forEach(b => b.addEventListener('click', async () => {
          app.sgRules = app.sgRules.filter(x => x.id !== b.dataset.sgDel);
          await syncSgToServer();
        }));
      }
    }

    async function syncSgToServer() {
      const app = state.storefrontApp;
      if (!app) return;
      saveState(); renderStorefrontState();
      try {
        await fetch(`/api/v1/storefront/instances/${encodeURIComponent(app.id)}/sg`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'Authorization': `Bearer ${app.ownerToken}` },
          body: JSON.stringify({ sgRules: app.sgRules, ownerToken: app.ownerToken })
        });
      } catch (e) {}
    }

    document.getElementById('delivSgForm').addEventListener('submit', async e => {
      e.preventDefault();
      const app = state.storefrontApp;
      if (!app) return;
      const port = document.getElementById('sgPortInput').value.trim().toUpperCase();
      const cidr = document.getElementById('sgIpInput').value.trim();
      if (!port || !cidr) return;
      app.sgRules.push({ id: 'sg-' + Date.now().toString(36), port, cidr, action: 'ALLOW' });
      document.getElementById('sgPortInput').value = '';
      await syncSgToServer();
      showToast(`安全组已放行 ${port}`, 'ok');
    });

    renderStorePlans();
    renderStorefrontState();

