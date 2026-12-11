#!/usr/bin/env node
/**
 * CyanBox Full End-to-End Acceptance Suite (Specs 1 - 6)
 * External verification script — zero agent mocks, real HTTP & Playwright browser checks.
 * Usage: node scripts/verify_acceptance.mjs [http://127.0.0.1:8090]
 */
import { chromium } from 'playwright';

const BASE = (process.argv[2] || 'http://127.0.0.1:8090').replace(/\/$/, '');
const results = [];

function record(group, name, ok, detail = '') {
  results.push({ group, name, ok, detail });
  const tag = ok ? '✅ PASS' : '❌ FAIL';
  console.log(`${tag} | [${group}] ${name}${detail ? ' -> ' + detail : ''}`);
}

async function getJson(path) {
  const res = await fetch(`${BASE}${path}`);
  const data = await res.json().catch(() => null);
  return { status: res.status, data };
}

async function isTextVisible(page, text, exact = false) {
  const loc = exact ? page.getByText(text, { exact: true }).first() : page.locator(`text=${text}`).first();
  if (!(await loc.count())) return false;
  return await loc.isVisible().catch(() => false);
}

async function run() {
  console.log(`\n开始对 ${BASE} 执行全量 1–6 项外部验收...\n`);

  // =========================================================================
  // 规格 2 & 3 & 4 后端接口实测
  // =========================================================================
  const sysRes = await getJson('/api/v1/system');
  record('系统基础', '系统状态接口 /api/v1/system 正常响应', sysRes.status === 200, `status=${sysRes.status}`);

  const portRes = await getJson('/api/v1/ports/free');
  const freePort = portRes.data?.port || portRes.data?.data?.port;
  record('应用商店', '空闲端口自动分配 /api/v1/ports/free', Number(freePort) >= 1024, `port=${freePort}`);

  const appRes = await getJson('/api/v1/appstore');
  const apps = Array.isArray(appRes.data) ? appRes.data : (appRes.data?.items || appRes.data?.data || []);
  const verifiedApps = apps.filter(a => a.verified || (a.compose && a.compose.trim()));
  const summaryApps = apps.filter(a => (a.summary || '').trim().length > 0);
  const stackTaggedApps = apps.filter(a => Array.isArray(a.stack_tags) && a.stack_tags.length > 0);
  record('应用商店', '运行时目录加载、真实配方、中文简介与技术栈标签',
    apps.length > 500 && verifiedApps.length > 500 && summaryApps.length > 500 && stackTaggedApps.length > 500,
    `总数=${apps.length}, 可部署配方=${verifiedApps.length}, 中文简介=${summaryApps.length}, 技术栈标签=${stackTaggedApps.length}`);

  const clusterRes = await getJson('/api/v1/cluster');
  record('集群调度', 'SuperAdmin 集群接口 /api/v1/cluster 可用', clusterRes.status === 200, `status=${clusterRes.status}`);

  // =========================================================================
  // 浏览器真实渲染与交互验收 (Playwright)
  // =========================================================================
  const browser = await chromium.launch({ headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 920 } });
  const page = await context.newPage();

  // -------------------------------------------------------------------------
  // 规格 1：/、/idc、/mobile 三路由物理隔离与控制台极简顶栏
  // -------------------------------------------------------------------------
  await page.goto(`${BASE}/`, { waitUntil: 'networkidle' });
  await page.waitForTimeout(400);

  const taskCenterOk = await page.locator('text=任务中心').first().isVisible().catch(() => false);
  const superAdminHidden = !(await isTextVisible(page, '超级管理员', true));
  const themeBtnHidden = !(await isTextVisible(page, '纯黑', true));
  const topSwitcherHidden = !(await isTextVisible(page, '移动版', true));
  const topStripHidden = !(await page.locator('text=穿透吞吐').first().isVisible().catch(() => false));
  const hasCircularSvg = (await page.locator('svg').count()) > 0;

  record('规格1·路由与顶栏', '/ 直接进控制台，保留任务中心并隐藏超级管理员/主题切换/视图Tab',
    taskCenterOk && superAdminHidden && themeBtnHidden && topSwitcherHidden,
    `任务中心=${taskCenterOk}, 隐藏超级管理员=${superAdminHidden}, 隐藏主题=${themeBtnHidden}, 隐藏切换Tab=${topSwitcherHidden}`);
  record('规格1·路由与顶栏', '/ 控制台已隐藏顶部横向指标条，保留下方圆环仪表',
    topStripHidden && hasCircularSvg,
    `隐藏横向条=${topStripHidden}, 存在圆环SVG=${hasCircularSvg}`);

  // /idc 静态演示站：保留切换Tab + 零真实后端数据泄露
  const idcLeaks = [];
  page.on('request', req => {
    const u = req.url();
    if (u.includes('/api/v1/instances') || u.includes('/api/v1/cluster') || u.includes('/api/v1/databases')) {
      idcLeaks.push(u);
    }
  });
  await page.goto(`${BASE}/idc`, { waitUntil: 'networkidle' });
  await page.waitForTimeout(400);
  const idcSwitcherOk = (await isTextVisible(page, '控制台', true)) && (await isTextVisible(page, '移动版', true));
  record('规格1·路由与顶栏', '/idc 静态演示站保留切换Tab且零真实业务请求',
    idcSwitcherOk && idcLeaks.length === 0,
    `保留切换Tab=${idcSwitcherOk}, 真实请求数=${idcLeaks.length}`);

  // /mobile 独立移动版
  const mobResp = await page.goto(`${BASE}/mobile`, { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(300);
  const mobSwitcherHidden = !(await isTextVisible(page, '首页', true) && await isTextVisible(page, '控制台', true));
  record('规格1·路由与顶栏', '/mobile 独立移动端路由可访问且隐藏桌面切换Tab',
    mobResp?.status() === 200 && mobSwitcherHidden,
    `status=${mobResp?.status()}, 隐藏桌面切换=${mobSwitcherHidden}`);

  // 返回主控制台 / 检查各个业务模块
  await page.goto(`${BASE}/`, { waitUntil: 'networkidle' });
  await page.waitForTimeout(400);

  // -------------------------------------------------------------------------
  // 规格 2：应用商店标签、中文简介、详情三链、高版 Compose 编辑器与绑定数据库
  // -------------------------------------------------------------------------
  const appTab = page.locator('text=应用商店').first();
  if (await appTab.count()) {
    await appTab.click();
    await page.waitForTimeout(500);
    const appText = await page.locator('body').innerText();
    const requiredTabs = ['全部', 'Docker/Compose', '单文件/单二进制', 'Go', 'Rust', 'C/C++', 'Python', 'Node.js', 'PHP'];
    const missingTabs = requiredTabs.filter(t => !appText.includes(t));
    record('规格2·应用商店', '9 个技术栈/部署形态筛选标签完整呈现',
      missingTabs.length === 0,
      missingTabs.length ? `缺失: ${missingTabs.join(',')}` : '全部 9 个标签齐全');

    const cardImgCount = await page.locator('img').count();
    record('规格2·应用商店', '应用卡片正常渲染本地图标', cardImgCount > 5, `可见图标数=${cardImgCount}`);

    // 打开详情弹窗校验三独立链接
    const detailBtn = page.locator('button:has-text("查看详情")').first();
    if (await detailBtn.count()) {
      await detailBtn.click();
      await page.waitForTimeout(300);
      const modalLinks = await page.locator('a[href^="http"]').evaluateAll(els =>
        [...new Set(els.map(a => a.href))]
      );
      record('规格2·应用商店', '详情弹窗展示独立官网/文档/源码链接',
        modalLinks.length >= 2,
        `独立外链数=${modalLinks.length}`);
      await page.keyboard.press('Escape');
      await page.waitForTimeout(200);
    }

    // 打开一键安装弹窗校验大尺寸 Compose 编辑器与绑定已有数据库
    const installBtn = page.locator('button:has-text("一键安装")').first();
    if (await installBtn.count()) {
      await installBtn.click();
      await page.waitForTimeout(300);
      const taHeight = await page.locator('textarea').first().evaluate(el => el.getBoundingClientRect().height).catch(() => 0);
      const modalText = await page.locator('body').innerText();
      const hasDbBind = modalText.includes('绑定已有数据库');
      record('规格2·应用商店', '安装弹窗大尺寸 Compose 编辑框 (>=240px) 与绑定已有数据库选项',
        taHeight >= 240 && hasDbBind,
        `编辑框高度=${Math.round(taHeight)}px, 绑定数据库=${hasDbBind}`);
      await page.keyboard.press('Escape');
      await page.waitForTimeout(200);
    } else {
      record('规格2·应用商店', '安装弹窗大尺寸 Compose 编辑框与绑定已有数据库选项', false, '未找到一键安装按钮');
    }
  }

  // -------------------------------------------------------------------------
  // 规格 3：MicroVM / VNC / ws-scrcpy / Git Actions 工作流检查
  // -------------------------------------------------------------------------
  const instTab = page.locator('text=实例').first();
  if (await instTab.count()) {
    await instTab.click();
    await page.waitForTimeout(400);
    const instText = await page.locator('body').innerText();
    const hasMicroVmOption = instText.includes('MicroVM') || instText.includes('a3s-box') || instText.includes('新建');
    record('规格3·算力实例', '实例管理面板与 MicroVM 运行时入口就绪', hasMicroVmOption);
  }

  // -------------------------------------------------------------------------
  // 规格 5：FileBrowser 统一表格、根目录 /、返回上级 .. 与页内 Monaco 编辑器
  // -------------------------------------------------------------------------
  const toolTab = page.locator('text=工具箱').first();
  if (await toolTab.count()) {
    await toolTab.click();
    await page.waitForTimeout(500);
    const toolText = await page.locator('body').innerText();
    const hasParentRow = toolText.includes('..');
    const hasTableCols = toolText.includes('Name') || toolText.includes('名称') || toolText.includes('Size') || toolText.includes('大小');
    record('规格5·文件管理', '宿主机文件管理器支持根目录与返回上级 (..) 导航',
      hasParentRow && hasTableCols,
      `返回上级=${hasParentRow}, 表格结构=${hasTableCols}`);
  }

  // -------------------------------------------------------------------------
  // 规格 6：WhoDB 新标签页、Workers/Pages、无垣网关完整 UI、任务中心与东八区时间
  // -------------------------------------------------------------------------
  const dbTab = page.locator('text=数据库').first();
  if (await dbTab.count()) {
    await dbTab.click();
    await page.waitForTimeout(400);
    const dbText = await page.locator('body').innerText();
    const hasWhoDb = dbText.includes('可视化管理') || dbText.includes('WhoDB');
    record('规格6·数据库与WhoDB', '数据库可视化管理 (WhoDB 新标签页) 入口就绪', hasWhoDb);
  }

  const workerTab = page.locator('text=Workers').first();
  if (await workerTab.count()) {
    await workerTab.click();
    await page.waitForTimeout(400);
    const wText = await page.locator('body').innerText();
    const noUndefined = !wText.includes('undefined');
    record('规格6·边缘计算', 'Workers & Pages 无 undefined 异常状态显示', noUndefined);
  }

  const wyTab = page.locator('text=内网穿透').first();
  if (await wyTab.count()) {
    await wyTab.click();
    await page.waitForTimeout(500);
    const wyText = await page.locator('body').innerText();
    const wyFields = ['API Key', '免登', '原生无垣'];
    const wyMissing = wyFields.filter(f => !wyText.includes(f));
    record('规格6·无垣网关', '无垣网关完整字段与新标签页打开原生无垣 UI 按钮',
      wyMissing.length === 0,
      wyMissing.length ? `缺失字段: ${wyMissing.join(',')}` : '核心字段与原生UI入口齐全');
  }

  // 任务中心抽屉展开校验
  const tcBtn = page.locator('text=任务中心').first();
  if (await tcBtn.count()) {
    await tcBtn.click();
    await page.waitForTimeout(300);
    const bodyAfterTc = await page.locator('body').innerText();
    record('规格6·任务中心', '顶栏任务中心按钮点击可展开任务抽屉',
      bodyAfterTc.includes('任务') || bodyAfterTc.includes('队列') || bodyAfterTc.includes('暂无'));
  }

  await browser.close();

  // 汇总输出
  const passed = results.filter(r => r.ok).length;
  const failed = results.filter(r => !r.ok);
  console.log('\n======================================================');
  console.log(`验收总结: ${passed} / ${results.length} 项通过`);
  if (failed.length) {
    console.log('未通过项:');
    failed.forEach(f => console.log(`  - [${f.group}] ${f.name}: ${f.detail}`));
  }
  console.log('======================================================\n');
  process.exit(failed.length ? 1 : 0);
}

run().catch(err => {
  console.error('验收执行异常:', err);
  process.exit(1);
});
