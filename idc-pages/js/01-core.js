window.IconifyProviders = { '': { resources: ['https://api.iconify.design'] } };

// --- SPLIT_BLOCK ---

tailwind.config = {
      theme: {
        extend: {
          fontFamily: {
            display: ['"Noto Serif SC"', 'serif'],
            sans: ['"Noto Serif SC"', 'serif'],
            mono: ['"JetBrains Mono"', 'Consolas', 'monospace']
          }
        }
      }
    };

// --- SPLIT_BLOCK ---

// [unwrapped open] (function () {
    'use strict';

    /* ---------------------------------------------------------------
       1. SHARED PERSISTENT STATE STORE
       --------------------------------------------------------------- */
    const STORAGE_KEY = 'cyanbox.unified.state.v3';
    const OWNER_KEY = 'cyanbox.storefront.owner';

    const DEFAULT_STATE = {
      currentView: 'portal',
      hudTheme: 'dark',
      hudRole: '超级管理员',
      hudActiveMod: 'overview',
      hudTabs: ['overview', 'compute', 'wuyuan'],
      mobTab: 'overview',
      selectedInstanceId: 'vm-zion-01',
      instanceTab: 'overview',
      computeLeftMode: 'instance',
      computeSubTab: 'microvm',
      toolboxSubTab: 'files',
      clusterSubTab: 'nodes',
      gitciSubTab: 'repos',
      backupSubTab: 'export',
      wuyuanMode: 'direct2053',
      selectedApplyPlanId: null,
      storefrontApp: null,
      switches: {
        direct50m: true,
        tinyauth: true,
        autoBackup: true,
        clamavRealtime: true,
        ntfyPush: true
      },
      metrics: {
        cpu: 0,
        memUsed: 0,
        memTotal: 1,
        load1: 0,
        load5: 0,
        load15: 0,
        diskPct: 0,
        diskRead: 0,
        diskWrite: 0,
        netRxMBs: 0,
        netTxMBs: 0,
        netRxMbps: 0,
        netTxMbps: 0,
        netIface: 'eth0',
        activeWrites: [],
        listeningPorts: [],
        diskMounts: [],
        powerWatts: 0,
        gpuAvailable: false,
        gpuName: '无 GPU',
        gpuUtil: 0,
        gpuVramUsed: 0,
        gpuVramTotal: 0,
        netThroughput: 0
      },
      instances: [],
      wuyuanRules: [],
      pendingDomains: [],
      clusterNodes: [],
      alertThresholds: { cpu: 85, mem: 90, disk: 88 },
      ociImages: [],
      ociVolumes: [],
      gitRepos: [],
      tomlSync: '[komodo]\nauto_sync = true\nrepo = "cyanbox/core"\n[builds.cyanbox]\nversion = "0.2.0"\nbuilder = "local-cyanbox"',
      workers: [],
      databases: [],
      files: [
        { path: 'wuyuan.toml', type: 'file', size: '1.4K', lang: 'ini', content: '[gateway]\nlisten = "127.0.0.1:19527"\nmode = "direct2053"\nbandwidth_mbps = 50\n' },
        { path: 'compose.yaml', type: 'file', size: '2.1K', lang: 'yaml', content: 'services:\n  web:\n    image: cyanbox/nginx:13\n    ports:\n      - "80:80"\n' }
      ],
      selectedFilePath: 'wuyuan.toml',
      processes: [],
      backups: [],
      templatesList: [],
      communityOci: [],
      appStoreItems: [],
      appStoreTotal: 0,
      notifications: {
        webhookUrl: '',
        ntfyServer: 'https://ntfy.sh',
        ntfyTopic: 'cyanbox-alerts'
      },
      eventLog: []
    };

    const STORE_PLANS = [
      { id: 'p-lite', name: '轻量容器', spec: '1核 / 1G / 4G', price: '¥19.9/月', desc: '适合个人博客、静态主页、小型接口与轻量网站托管。' },
      { id: 'p-std', name: '标准微虚机', spec: '2核 / 2G / 8G', price: '¥39.9/月', desc: '独立系统环境隔离，适合部署代码托管、数据库或常用服务。' },
      { id: 'p-perf', name: '高性能算力', spec: '4核 / 8G / 16G', price: '¥69.9/月', desc: '适合高并发网站、自动化打包构建与全栈应用长期运行。' },
      { id: 'p-linux-desk', name: 'Linux 云电脑', spec: '2核 / 4G / 16G (DWM / XFCE)', price: '¥49.9/月', desc: '打开浏览器就能用的轻量 Linux 远程桌面，适合日常办公与网页多开。' },
      { id: 'p-win-ltsc', name: 'Windows 云桌面', spec: '4核 / 8G / 32G (LTSC)', price: '¥89.9/月', desc: '纯净长期服务版 Windows 远程桌面，适合软件挂机与习惯 Win 环境的用户。' },
      { id: 'p-redroid', name: 'ReDroid 云手机', spec: '4核 / 4G / 16G (Android 11/14)', price: '¥59.9/月', desc: '网页低延迟操控的云端安卓手机，支持远程装应用与 ADB 调试。' }
    ];

    const PROCESS_DICTIONARY = {
      'firecracker': '微虚机引擎：为每个独立系统提供互不干扰的安全运行环境。',
      'kiri-daemon': '容器引擎：负责管理轻量应用容器的启停、网络与端口自动发现。',
      'wuyuan-gw': '无垣网关 (127.0.0.1:19527)：负责网页、SSH 与远程桌面的公网域名访问。',
      'workerd': '边缘函数引擎：毫秒级运行轻量接口脚本与静态网页。',
      'tinyauth': '统一登录保护：为需要授权的服务加上一层安全登录拦截。',
      'gogs': '私有代码库：轻量级代码托管与提交自动触发构建服务。',
      'postgres': 'PostgreSQL 数据库：用于存储控制台、应用与业务数据。',
      'redis-server': 'Redis 缓存：负责高速缓存登录状态与接口限流。',
      'clamd': 'ClamAV 安全查杀：实时检测磁盘中的可疑脚本与恶意文件。',
      'komodo-periphery': '集群探针：同步远程主机负载并负责自动打包部署。'
    };

    const SIX_BOXES = [
      { box: '浏览器', items: ['Chromium', 'Kiosk'], desc: '隔离浏览与全屏信息亭沙盒', image: 'linuxserver/chromium:kiosk', port: 3000 },
      { box: '桌面', items: ['Suckless DWM', 'XFCE'], desc: '网页端轻量化 Linux 图形桌面', image: 'cyanbox/desktop-dwm:alpine', port: 6901 },
      { box: '服务端', items: ['Nginx', 'Caddy', 'Node', 'Python', 'Go', 'PHP'], desc: '常用 Web 运行环境与反代套件', image: 'cyanbox/server-caddy:latest', port: 80 },
      { box: '开发环境', items: ['Go', 'Rust', 'Java', 'Python', 'Android ReDroid'], desc: '远程编译调试与安卓真机环境', image: 'cyanbox/dev-polyglot:latest', port: 22 },
      { box: '安全审计', items: ['mitmproxy', 'Bettercap', 'tcpdump', 'Zeek', 'Suricata'], desc: '抓包分析、入侵检测与蜜罐取证', image: 'cyanbox/sec-toolkit:latest', port: 8081 },
      { box: 'Agent沙箱', items: ['一次性隔离沙盒'], desc: '任务执行完毕自动清理的阅后即焚环境', image: 'cyanbox/agent-ephemeral:latest', port: 9000 }
    ];

    const COMMUNITY_OCI = [
      { source: 'PandaStack', title: 'PandaStack 全栈工具箱', desc: '新手友好的中文常用服务组合，内置镜像加速与一键编排', image: 'pandastack/suite:latest', port: 8080 },
      { source: 'Pullrun', title: 'Pullrun 极速启动器', desc: '单条命令自动拉取并映射默认端口，免去繁琐参数配置', image: 'pullrun/runner:v2', port: 9090 },
      { source: 'E2B', title: 'E2B 代码执行沙盒', desc: '专为 AI Agent 与自动化脚本设计的秒级安全隔离运行环境', image: 'e2bdev/code-interpreter:latest', port: 49999 },
      { source: 'Cua Spaces', title: 'Cua Spaces 图形操作沙盒', desc: '支持鼠标键盘视觉操控的容器化桌面工作空间', image: 'trycua/cua-ubuntu:latest', port: 6901 },
      { source: 'LinuxServer.io', title: 'LinuxServer 桌面与媒体集', desc: '社区标准的浏览器桌面与影音管理工具，权限规范自动更新', image: 'lscr.io/linuxserver/webtop:latest', port: 3000 },
      { source: 'ReDroid', title: 'ReDroid 安卓云手机 (11/14)', desc: '纯容器化运行的原生安卓系统，支持 GPU 渲染与网页投屏', image: 'redroid/redroid:14.0.0-latest', port: 6080 }
    ];

    const APP_STORE_ITEMS = [
      { id: 'app-halo', cat: 'Docker/Compose', title: 'Halo 现代博客', ver: '2.19', port: 8090, desc: '开箱即用的开源个人博客与内容发布系统' },
      { id: 'app-uptime', cat: 'Docker/Compose', title: 'Uptime Kuma 监控', ver: '1.23', port: 3001, desc: '网站与端口存活监测仪表盘' },
      { id: 'app-caddy', cat: 'Go/Rust/C++ 单二进制', title: 'Caddy v2 网关', ver: '2.8', port: 443, desc: '自动申请 HTTPS 证书的单文件 Web 服务' },
      { id: 'app-pb', cat: 'Go/Rust/C++ 单二进制', title: 'PocketBase 后端', ver: '0.23', port: 8091, desc: '内置 SQLite 与管理面板的单文件后端' },
      { id: 'app-vault', cat: 'Go/Rust/C++ 单二进制', title: 'Vaultwarden 密码库', ver: '1.32', port: 8082, desc: 'Rust 编写的轻量私有密码管理器' },
      { id: 'app-openwebui', cat: 'Python/Node (awesome-selfhosted)', title: 'Memos 碎片笔记', ver: '0.22', port: 5230, desc: '隐私优先的开源 Markdown 卡片笔记' },
      { id: 'app-n8n', cat: 'Python/Node (awesome-selfhosted)', title: 'n8n 自动化流', ver: '1.68', port: 5678, desc: '可视化节点连接定时任务与 Webhook 自动化' },
      { id: 'app-alist', cat: '1Panel localApps.zip', title: 'AList 网盘聚合', ver: '3.38', port: 5244, desc: '挂载本地磁盘、S3 与主流网盘的文件目录' },
      { id: 'app-frp', cat: '1Panel localApps.zip', title: '1Panel 兼容应用包', ver: '1.10', port: 8880, desc: '标准 localApps.zip 格式即导即用应用模板' }
    ];

    let state = loadState();
    function loadState() {
      const base = JSON.parse(JSON.stringify(DEFAULT_STATE));
      try {
        const raw = localStorage.getItem(STORAGE_KEY);
        if (raw) {
          const saved = JSON.parse(raw);
          for (const k of ['currentView','hudTheme','hudActiveMod','hudTabs','mobTab','selectedInstanceId','instanceTab','computeLeftMode','toolboxSubTab','clusterSubTab','gitciSubTab','backupSubTab','selectedApplyPlanId','storefrontApp','switches']) {
            if (saved[k] !== undefined) base[k] = saved[k];
          }
        }
      } catch (e) {}
      return base;
    }
    function saveState() {
      try {
        const prefs = {};
        for (const k of ['currentView','hudTheme','hudActiveMod','hudTabs','mobTab','selectedInstanceId','instanceTab','computeLeftMode','toolboxSubTab','clusterSubTab','gitciSubTab','backupSubTab','selectedApplyPlanId','storefrontApp','switches']) {
          prefs[k] = state[k];
        }
        localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
      } catch (e) {}
    }

    async function apiJson(url, opts = {}) {
      const res = await fetch(url, opts);
      const data = await res.json().catch(() => ({ ok: false, error: 'HTTP ' + res.status }));
      if (!res.ok && data && !data.error) data.error = 'HTTP ' + res.status;
      return data;
    }

    function safeNum(v, fallback = 0) {
      const n = Number(v);
      return Number.isFinite(n) ? n : fallback;
    }
    function safeFixed(v, digits = 1, fallback = '0.0') {
      const n = Number(v);
      return Number.isFinite(n) ? n.toFixed(digits) : fallback;
    }
    function safeStr(v, fallback = '-') {
      return v === undefined || v === null || v === '' ? fallback : String(v);
    }

    state.auth = { authenticated: true, isLoopback: true, mode: 'live', role: 'Admin' };

    async function checkAuthSession() {
      try {
        const s = await apiJson('/api/v1/auth/session');
        if (s && s.ok) {
          state.auth = {
            authenticated: true,
            isLoopback: Boolean(s.isLoopback),
            mode: 'live',
            role: s.role || 'Admin'
          };
        }
      } catch (e) {}
      return state.auth;
    }

    // Route separation: / -> Console, /idc -> Static Showcase, /mobile -> Standalone Mobile
    if (window.__CYANBOX_STATIC_ONLY__ || location.pathname.startsWith('/idc')) {
      state.currentView = 'portal';
    } else if (location.pathname.startsWith('/mobile')) {
      state.currentView = 'mobile';
    } else {
      state.currentView = 'hud';
      if (location.pathname.startsWith('/console')) {
        document.querySelectorAll('.view-switch-btn[data-view="portal"], .view-switch-btn[data-view="mobile"]').forEach(btn => {
          btn.classList.add('hidden');
        });
      }
    }

    window.formatUtc8 = function (ts, timeOnly = false) {
      const d = ts ? new Date(ts) : new Date();
      if (Number.isNaN(d.getTime())) return String(ts || '');
      const fmt = new Intl.DateTimeFormat('zh-CN', {
        timeZone: 'Asia/Shanghai',
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
        hour12: false
      });
      const parts = Object.fromEntries(fmt.formatToParts(d).map(p => [p.type, p.value]));
      const hms = `${parts.hour}:${parts.minute}:${parts.second}`;
      return timeOnly ? hms : `${parts.year}-${parts.month}-${parts.day} ${hms} UTC+8`;
    };

    const asyncTasks = (window.__cyanboxAsyncTasks = window.__cyanboxAsyncTasks || []);
    function updateTaskBadge() {
      const badge = document.getElementById('hudTaskCenterBadge');
      if (!badge) return;
      const active = asyncTasks.filter(t => !t.done).length;
      badge.textContent = String(active > 0 ? active : asyncTasks.length);
    }

    function renderAsyncTaskStack() {
      updateTaskBadge();
      const stack = document.getElementById('asyncTaskCenterStack');
      if (!stack) return;
      const visible = asyncTasks.filter(t => !t.collapsed).slice(-3);
      stack.innerHTML = visible.map(t => `
        <div class="pointer-events-auto border shadow-2xl font-mono text-xs"
          style="background: var(--hud-panel); border-color: var(--hud-line-strong); color: var(--hud-text);">
          <div class="px-3 py-2 border-b flex items-center justify-between gap-2" style="border-color: var(--hud-line);">
            <div class="flex items-center gap-2 min-w-0">
              <iconify-icon icon="${t.done ? (t.failed ? 'lucide:alert-circle' : 'lucide:check-circle-2') : 'lucide:loader-2'}"
                class="text-sm ${t.done ? '' : 'animate-spin'} shrink-0"
                style="color: ${t.failed ? '#f59e0b' : 'var(--hud-teal)'};"></iconify-icon>
              <span class="font-bold truncate" style="color: var(--hud-white);">${escapeHtml(t.title)}</span>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <span class="tabular-nums text-[11px]" style="color: var(--hud-teal);">${Math.round(t.pct)}%</span>
              <button type="button" data-task-collapse="${escapeHtml(t.id)}" class="px-1.5 py-0.5 border text-[10px] opacity-80 hover:opacity-100" style="border-color: var(--hud-line);">收起</button>
            </div>
          </div>
          <div class="w-full h-1.5" style="background: var(--hud-line);">
            <div class="h-full transition-all duration-300" style="width: ${t.pct}%; background: ${t.failed ? '#f59e0b' : 'var(--hud-teal)'};"></div>
          </div>
          <pre class="p-2.5 max-h-32 overflow-y-auto text-[11px] leading-relaxed whitespace-pre-wrap" style="background: var(--hud-bg); color: var(--hud-text);">${escapeHtml(t.logs.join('\n'))}</pre>
        </div>
      `).join('');
      stack.querySelectorAll('[data-task-collapse]').forEach(btn => {
        btn.addEventListener('click', () => {
          const item = asyncTasks.find(x => x.id === btn.dataset.taskCollapse);
          if (item) { item.collapsed = true; renderAsyncTaskStack(); }
        });
      });
      stack.querySelectorAll('pre').forEach(pre => { pre.scrollTop = pre.scrollHeight; });
    }

    function renderTaskCenterModal() {
      const body = document.getElementById('taskCenterModalBody');
      if (!body) return;
      if (!asyncTasks.length) {
        body.innerHTML = `<div class="p-6 text-center opacity-70">暂无异步任务记录</div>`;
        return;
      }
      body.innerHTML = [...asyncTasks].reverse().map(t => `
        <div class="border p-3 space-y-2" style="border-color: var(--hud-line); background: var(--hud-bg);">
          <div class="flex items-center justify-between gap-2">
            <div class="font-bold truncate" style="color: var(--hud-white);">${escapeHtml(t.title)}</div>
            <div class="flex items-center gap-2 shrink-0 text-[11px]">
              <span class="opacity-70">${escapeHtml(t.updatedAt)}</span>
              <span style="color: ${t.failed ? '#f59e0b' : 'var(--hud-teal)'};">${t.done ? (t.failed ? '失败' : '完成') : `${Math.round(t.pct)}%`}</span>
              <button type="button" data-task-reopen="${escapeHtml(t.id)}" class="px-2 py-0.5 border text-[10px]" style="border-color: var(--hud-line);">悬浮查看</button>
            </div>
          </div>
          <pre class="p-2 max-h-36 overflow-y-auto text-[11px] whitespace-pre-wrap border" style="border-color: var(--hud-line); background: var(--hud-panel);">${escapeHtml(t.logs.join('\n'))}</pre>
        </div>
      `).join('');
      body.querySelectorAll('[data-task-reopen]').forEach(btn => {
        btn.addEventListener('click', () => {
          const item = asyncTasks.find(x => x.id === btn.dataset.taskReopen);
          if (item) {
            item.collapsed = false;
            document.getElementById('taskCenterModal')?.classList.add('hidden');
            renderAsyncTaskStack();
          }
        });
      });
    }

    window.showAsyncProgress = function (title, pct, logLine, done = false, taskKey = null) {
      const id = taskKey || ('local-' + (title || 'task'));
      let task = asyncTasks.find(t => t.id === id);
      if (!task) {
        task = {
          id,
          title: title || '执行任务',
          pct: 0,
          done: false,
          failed: false,
          collapsed: false,
          logs: [],
          updatedAt: window.formatUtc8()
        };
        asyncTasks.push(task);
        if (asyncTasks.length > 30) asyncTasks.shift();
      }
      if (title) task.title = title;
      task.pct = Math.max(0, Math.min(100, safeNum(pct, 0)));
      task.done = !!done;
      task.failed = String(title || '').includes('失败') || String(title || '').includes('异常');
      task.collapsed = false;
      task.updatedAt = window.formatUtc8();
      if (logLine) {
        task.logs.push(`[${window.formatUtc8(null, true)}] ${logLine}`);
        if (task.logs.length > 80) task.logs.shift();
      }
      renderAsyncTaskStack();
      if (!document.getElementById('taskCenterModal')?.classList.contains('hidden')) renderTaskCenterModal();
    };

    window.runAsyncTask = async function ({ title, url, method = 'POST', body = null, onDone }) {
      const taskKey = 'task-' + Date.now() + '-' + Math.random().toString(36).slice(2, 6);
      window.showAsyncProgress(title || '执行异步任务', 12, `发起请求 ${method} ${url}`, false, taskKey);
      try {
        const opts = { method, headers: { 'Content-Type': 'application/json' } };
        if (body !== null && body !== undefined) opts.body = typeof body === 'string' ? body : JSON.stringify(body);
        const res = await apiJson(url, opts);
        if (!res.ok) {
          window.showAsyncProgress((title || '任务') + ' (失败)', 100, `错误: ${res.error || '请求失败'}`, true, taskKey);
          showToast(res.error || '操作失败', 'warn');
          return res;
        }
        const taskId = res.taskId || res.task_id;
        if (taskId) {
          let lastLogCount = 0;
          let finalStatus = 'running';
          let finalMsg = '';
          for (let i = 0; i < 240; i++) {
            await new Promise(r => setTimeout(r, 500));
            const t = await apiJson('/api/v1/tasks/' + encodeURIComponent(taskId));
            const st = t.task?.status || 'running';
            finalStatus = st;
            const out = t.task?.output || {};
            const pct = out.progress ?? Math.min(92, 20 + i * 2);
            const lines = Array.isArray(out.logs) ? out.logs : (out.log ? String(out.log).split('\n') : []);
            const isDone = st === 'completed' || st === 'done' || st === 'success' || st === 'failed';
            const displayTitle = st === 'failed' ? `${title || '任务'} (失败)` : title;
            if (lines.length > lastLogCount) {
              const newLines = lines.slice(lastLogCount);
              lastLogCount = lines.length;
              finalMsg = newLines[newLines.length - 1] || out.message || `状态: ${st}`;
              window.showAsyncProgress(displayTitle, pct, newLines.join('\n'), isDone, taskKey);
            } else {
              finalMsg = out.error || out.message || `状态: ${st}`;
              if (isDone) window.showAsyncProgress(displayTitle, isDone ? 100 : pct, finalMsg, true, taskKey);
            }
            if (isDone) break;
          }
          if (finalStatus === 'failed') {
            showToast(finalMsg || '任务执行失败', 'warn');
            return { ...res, ok: false, error: finalMsg || '任务执行失败' };
          }
        } else {
          window.showAsyncProgress(title, 100, res.message || '执行完成', true, taskKey);
        }
        if (typeof onDone === 'function') await onDone(res);
        return res;
      } catch (e) {
        window.showAsyncProgress((title || '任务') + ' (异常)', 100, String(e), true, taskKey);
        return { ok: false, error: String(e) };
      }
    };

    document.getElementById('hudTaskCenterBtn')?.addEventListener('click', () => {
      renderTaskCenterModal();
      document.getElementById('taskCenterModal')?.classList.remove('hidden');
    });
    document.getElementById('taskCenterCloseBtn')?.addEventListener('click', () => {
      document.getElementById('taskCenterModal')?.classList.add('hidden');
    });
    document.getElementById('taskCenterClearDoneBtn')?.addEventListener('click', () => {
      for (let i = asyncTasks.length - 1; i >= 0; i--) {
        if (asyncTasks[i].done) asyncTasks.splice(i, 1);
      }
      renderAsyncTaskStack();
      renderTaskCenterModal();
    });

    function escapeHtml(str) {
      return String(str).replace(/[&<>"']/g, s => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[s]));
    }

    function showToast(msg, type = 'info') {
      const root = document.getElementById('toastRoot');
      const el = document.createElement('div');
      const borderCol = type === 'ok' ? 'border-emerald-500/70' : type === 'warn' ? 'border-amber-500/70' : 'border-zinc-700';
      el.className = `pointer-events-auto bg-zinc-950/95 text-zinc-100 border ${borderCol} px-4 py-2.5 text-xs font-mono shadow-xl flex items-center gap-2`;
      el.innerHTML = `<iconify-icon icon="${type === 'ok' ? 'lucide:check-circle-2' : type === 'warn' ? 'lucide:alert-triangle' : 'lucide:info'}" class="text-sm shrink-0"></iconify-icon><span>${escapeHtml(msg)}</span>`;
      root.appendChild(el);
      if (window.gsap) gsap.fromTo(el, { y: 12, opacity: 0 }, { y: 0, opacity: 1, duration: 0.22, ease: 'power2.out' });
      setTimeout(() => {
        if (window.gsap) gsap.to(el, { y: -8, opacity: 0, duration: 0.2, onComplete: () => el.remove() });
        else el.remove();
      }, 2800);
    }

    function notifyEvent(level, msg, type = 'info') {
      const ts = window.formatUtc8(null, true);
      state.eventLog.unshift({ ts, level, msg });
      if (state.eventLog.length > 25) state.eventLog.length = 25;
      saveState();
      showToast(msg, type);
      if ('Notification' in window && Notification.permission === 'granted') {
        try { new Notification('锡安匣 · ' + level, { body: msg }); } catch (e) {}
      }
      if (state.currentView === 'hud' && state.hudActiveMod === 'backup') renderBackupModule();
    }

    window.copyText = function (txt, label) {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(txt).then(() => showToast((label || '内容') + '已复制', 'ok')).catch(() => fallbackCopy(txt, label));
      } else fallbackCopy(txt, label);
    };
    function fallbackCopy(txt, label) {
      const ta = document.createElement('textarea');
      ta.value = txt; ta.style.position = 'fixed'; ta.style.opacity = '0';
      document.body.appendChild(ta); ta.select();
      try { document.execCommand('copy'); showToast((label || '内容') + '已复制', 'ok'); } catch (e) {}
      ta.remove();
    }
    window.copyTextById = function (id) {
      const el = document.getElementById(id);
      if (el) window.copyText(el.textContent.trim(), '信息');
    };

    const modalOverlay = document.getElementById('modalOverlay');
    const modalTitle = document.getElementById('modalTitle');
    const modalBody = document.getElementById('modalBody');
    function openModal(title, html) {
      modalTitle.textContent = title;
      modalBody.innerHTML = html;
      modalOverlay.classList.remove('hidden');
      modalOverlay.classList.add('flex');
      if (window.gsap) gsap.fromTo('#modalCard', { scale: 0.96, opacity: 0 }, { scale: 1, opacity: 1, duration: 0.2, ease: 'power2.out' });
    }
    function closeModal() {
      modalOverlay.classList.add('hidden');
      modalOverlay.classList.remove('flex');
      modalBody.innerHTML = '';
    }
    document.getElementById('modalCloseBtn').addEventListener('click', closeModal);
    modalOverlay.addEventListener('click', e => { if (e.target === modalOverlay) closeModal(); });

    /* ---------------------------------------------------------------
       2. XTERM.JS WEB SSH DRAWER (Reusable across View 2 & View 3)
       --------------------------------------------------------------- */
    window.openXtermModal = function (hostLabel = 'root@zion-core-vm') {
      openModal(`网页终端 / SSH · ${hostLabel}`, `<div id="xtermMount" class="w-full h-[420px] bg-black p-2 border border-zinc-800"></div>`);
      const mount = document.getElementById('xtermMount');
      if (window.Terminal) {
        const term = new window.Terminal({
          cursorBlink: true,
          fontFamily: '"JetBrains Mono", monospace',
          fontSize: 13,
          theme: { background: '#000000', foreground: '#e4e4e7', cursor: '#98e0cf' },
          rows: 20, cols: 82
        });
        term.open(mount);
        term.writeln(`\x1b[36m锡安匣 · CyanBox xterm.js SSH 通道已建立\x1b[0m`);
        term.writeln(`Connected to ${hostLabel} (WuYuan 127.0.0.1:19527)`);
        term.writeln(`输入 help 查看可用指令\r\n`);
        let buf = '';
        const prompt = () => term.write(`\x1b[32m${hostLabel}:~#\x1b[0m `);
        prompt();
        term.onData(d => {
          if (d === '\r') {
            term.write('\r\n');
            const cmd = buf.trim(); buf = '';
            if (cmd === 'help') term.writeln('指令: uname -a | kiri ps | wuyuan status | free -h | clear');
            else if (cmd === 'uname -a') term.writeln('Linux cyanbox-hk01 6.8.0-45-generic #45-CyanBox SMP x86_64 GNU/Linux');
            else if (cmd === 'kiri ps') state.instances.forEach(i => term.writeln(`${i.id.padEnd(18)} ${i.status.padEnd(8)} ${i.ip}:${i.primaryPort}`));
            else if (cmd === 'wuyuan status') term.writeln(`WuYuan 127.0.0.1:19527 | ${state.wuyuanMode} | 规则数 ${state.wuyuanRules.length}`);
            else if (cmd === 'free -h') term.writeln(`Mem: ${state.metrics.memTotal}Gi total, ${state.metrics.memUsed.toFixed(1)}Gi used`);
            else if (cmd === 'clear') term.clear();
            else if (cmd) term.writeln(`exec [${cmd}] -> exit 0`);
            prompt();
          } else if (d === '\u007F') {
            if (buf.length) { buf = buf.slice(0, -1); term.write('\b \b'); }
          } else {
            buf += d; term.write(d);
          }
        });
      } else {
        mount.innerHTML = '<div class="font-mono text-xs text-zinc-400 p-4">xterm.js 加载中，请稍候重试...</div>';
      }
    };

    /* ---------------------------------------------------------------
       3. TOP-RIGHT VIEW SWITCHER
       --------------------------------------------------------------- */
    let activeNoVncRfb = null;
    let activeTtyWs = null;
    let activeTtyTerm = null;
    function disposeActiveInstanceSessions() {
      if (activeNoVncRfb) {
        try { activeNoVncRfb.disconnect(); } catch (e) {}
        activeNoVncRfb = null;
      }
      if (activeTtyWs) {
        try { activeTtyWs.close(); } catch (e) {}
        activeTtyWs = null;
      }
      if (activeTtyTerm) {
        try { activeTtyTerm.dispose(); } catch (e) {}
        activeTtyTerm = null;
      }
    }

    window.switchView = function (view, hudMod) {
      if (view !== 'hud') disposeActiveInstanceSessions();
      state.currentView = view;
      if (hudMod) {
        if (!state.hudTabs.includes(hudMod)) state.hudTabs.push(hudMod);
        state.hudActiveMod = hudMod;
      }
      saveState();
      ['portal', 'hud', 'mobile'].forEach(v => {
        const el = document.getElementById(v === 'portal' ? 'view-landing' : 'view-' + v);
        if (v === view) {
          el.classList.remove('hidden-view');
          if (window.gsap) gsap.fromTo(el, { opacity: 0 }, { opacity: 1, duration: 0.22, ease: 'power2.out' });
        } else {
          el.classList.add('hidden-view');
        }
      });
      document.querySelectorAll('.view-switch-btn').forEach(btn => {
        const active = btn.dataset.view === view;
        const hideInConsole = location.pathname.startsWith('/console') && btn.dataset.view !== 'hud' ? ' hidden' : '';
        btn.className = `view-switch-btn min-h-[34px] px-3 py-1 text-xs font-medium tracking-tight whitespace-nowrap shrink-0 flex items-center gap-1.5 transition-colors ${active ? 'text-white bg-zinc-800' : 'text-zinc-400 hover:text-white'}${hideInConsole}`;
      });
      if (view === 'hud') {
        applyHudTheme();
        openHudModule(state.hudActiveMod);
        setTimeout(() => { if (window.HaloEngine) window.HaloEngine.resize(); }, 60);
      } else if (view === 'mobile') {
        renderMobileConsole();
        if (window.updateLiquidDockLens) window.updateLiquidDockLens(true);
      } else {
        resizeHeroCanvas();
      }
    };
    document.querySelectorAll('.view-switch-btn').forEach(btn => btn.addEventListener('click', () => {
      const target = btn.dataset.view;
      if (target === 'portal') {
        if (!location.pathname.startsWith('/idc')) { history.pushState({}, '', '/idc'); }
        window.switchView('portal');
      } else if (target === 'mobile') {
        if (!location.pathname.startsWith('/mobile')) { history.pushState({}, '', '/mobile'); }
        window.switchView('mobile');
      } else {
        if (location.pathname !== '/' && !location.pathname.startsWith('/console')) { history.pushState({}, '', '/'); }
        window.switchView('hud');
      }
    }));

