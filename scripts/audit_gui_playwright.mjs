import { createRequire } from 'module';
import fs from 'fs';
import path from 'path';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright-core');

(async () => {
  const baseUrl = process.env.CYANBOX_URL || 'http://127.0.0.1:8090';
  const outDir = path.resolve('.scratch/e2e-screenshots');
  fs.mkdirSync(outDir, { recursive: true });

  const execPath = process.env.CHROMIUM_PATH || (fs.existsSync('/home/zephyr/.cache/ms-playwright/chromium-1254/chrome-linux64/chrome') ? '/home/zephyr/.cache/ms-playwright/chromium-1254/chrome-linux64/chrome' : undefined);
  const browser = await chromium.launch({ headless: true, ...(execPath ? { executablePath: execPath } : {}) });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();

  const consoleErrors = [];
  const failedApis = [];
  let popupOpened = false;
  context.on('page', () => { popupOpened = true; });
  page.on('console', msg => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', err => consoleErrors.push(err.message));
  page.on('response', resp => {
    if (resp.url().includes('/api/v1/') && resp.status() >= 400) {
      failedApis.push(`${resp.status()} ${resp.url()}`);
    }
  });

  // 1. Check /idc (Static Showcase Portal): must NOT have self-sign or "打开控制台"
  await page.goto(baseUrl + '/idc', { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(700);
  await page.screenshot({ path: path.join(outDir, '01-idc-portal.png') });
  const portalVisible = await page.locator('#view-portal').evaluate(el => !el.classList.contains('hidden-view'));
  const portalHasSelfSign = await page.locator('#previewApproveBtn').count();
  const portalHasOpenConsole = await page.locator('#provisionedDeliveryArea button:has-text("打开控制台")').count();
  if (!portalVisible || portalHasSelfSign > 0 || portalHasOpenConsole > 0) {
    throw new Error(`/idc portal check failed: visible=${portalVisible}, selfSign=${portalHasSelfSign}, openConsole=${portalHasOpenConsole}`);
  }

  // 2. Check /mobile: standalone mobile view
  await page.goto(baseUrl + '/mobile', { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(700);
  const mobileVisible = await page.locator('#view-mobile').evaluate(el => !el.classList.contains('hidden-view'));
  if (!mobileVisible) {
    throw new Error('/mobile failed to render mobile view');
  }
  await page.screenshot({ path: path.join(outDir, '01-mobile.png') });

  // 3. Check / (Console directly) & Task Center button
  await page.goto(baseUrl + '/', { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(900);
  const hudVisible = await page.locator('#view-hud').evaluate(el => !el.classList.contains('hidden-view'));
  const hasTaskCenter = await page.locator('#hudTaskCenterBtn').count();
  if (!hudVisible || !hasTaskCenter) {
    throw new Error(`/ console check failed: hudVisible=${hudVisible}, hasTaskCenter=${hasTaskCenter}`);
  }

  // 4. Click all 11 primary modules
  const mods = ['overview', 'cluster', 'compute', 'templates', 'appstore', 'gitci', 'workers', 'wuyuan', 'databases', 'toolbox', 'backup'];
  for (const mod of mods) {
    await page.click(`.hud-nav-item[data-mod="${mod}"]`);
    await page.waitForTimeout(450);
    await page.screenshot({ path: path.join(outDir, `02-hud-${mod}.png`) });
  }

  // 5. Verify Databases WhoDB opens in new tab (target="_blank")
  await page.click('.hud-nav-item[data-mod="databases"]');
  await page.waitForTimeout(400);
  const dbBlankLinks = await page.locator('#hud-mod-databases a[target="_blank"]').count();
  if (dbBlankLinks === 0) {
    throw new Error('Databases module missing target="_blank" WhoDB link');
  }

  // 6. Verify Workers has Monaco edit & Delete buttons
  await page.click('.hud-nav-item[data-mod="workers"]');
  await page.waitForTimeout(400);
  const hasWkEdit = await page.locator('[data-edit-wk]').count();
  const hasWkDel = await page.locator('[data-del-wk]').count();
  if (!hasWkEdit || !hasWkDel) {
    throw new Error(`Workers missing buttons: edit=${hasWkEdit}, del=${hasWkDel}`);
  }

  // 7. Verify WuYuan full control panel & new-tab native UI button
  await page.click('.hud-nav-item[data-mod="wuyuan"]');
  await page.waitForTimeout(500);
  const hasWyNativeBtn = await page.locator('#wyOpenNativeBtn').count();
  const hasWyAct = await page.locator('[data-wy-act="restart"]').count();
  if (!hasWyNativeBtn || !hasWyAct) {
    throw new Error(`WuYuan missing controls: nativeBtn=${hasWyNativeBtn}, restart=${hasWyAct}`);
  }

  // 8. Verify Toolbox FileBrowser starts at /, supports .. navigation, and Monaco opens in-page
  await page.click('.hud-nav-item[data-mod="toolbox"]');
  await page.waitForTimeout(700);
  const fbPathText = await page.locator('[data-fb-cwd]').innerText().catch(() => '');
  if (!fbPathText.includes('/')) {
    throw new Error(`Toolbox FileBrowser did not start at /: got "${fbPathText}"`);
  }
  const tmpDirBtn = page.locator('[data-fb-dir="/tmp"]').first();
  if (await tmpDirBtn.count()) {
    await tmpDirBtn.click();
    await page.waitForTimeout(600);
    const parentRowCount = await page.locator('[data-fb-dir="/"]').count();
    if (!parentRowCount) {
      throw new Error('FileBrowser missing .. parent directory navigation row');
    }
  }
  const fbEditBtn = page.locator('[data-fb-edit*="e2e-large.txt"], button[data-fb-edit$=".txt"], button[data-fb-edit$=".log"]').first();
  if (await fbEditBtn.count()) {
    await fbEditBtn.click();
    await page.waitForTimeout(700);
    const saveVisible = await page.locator('#fbMonacoSaveBtn').count();
    if (!saveVisible || popupOpened) {
      throw new Error(`Toolbox Monaco editor did not open cleanly in-page (saveVisible=${saveVisible}, popupOpened=${popupOpened})`);
    }
    await page.screenshot({ path: path.join(outDir, '03-toolbox-monaco-modal.png') });
    await page.click('#fbMonacoBackBtn');
  }

  // 9. Verify Local Image Registry has delete/prune actions & Runtimes tab works
  await page.click('.hud-nav-item[data-mod="compute"]');
  await page.waitForTimeout(300);
  await page.click('[data-col2-cmode="images"]');
  await page.waitForTimeout(400);
  const hasPrune = await page.locator('#imgPruneBtn').count();
  if (!hasPrune) throw new Error('Local image registry missing prune button');
  await page.click('[data-col2-cmode="runtimes"]');
  await page.waitForTimeout(400);
  await page.screenshot({ path: path.join(outDir, '04-hud-runtimes.png') });

  // 10. Test Light Theme
  await page.click('#hudHeaderThemeBtn');
  await page.waitForTimeout(400);
  await page.screenshot({ path: path.join(outDir, '05-hud-light-theme.png') });
  await page.click('#hudHeaderThemeBtn');

  // 11. Assert zero undefined / NaN in DOM
  const bodyText = await page.evaluate(() => document.body.innerText);
  const hasUndef = /\bundefined\b/.test(bodyText);
  const hasNaN = /\bNaN\b/.test(bodyText);

  await browser.close();

  console.log('Screenshots saved to:', outDir);
  console.log('Console errors:', consoleErrors.length, consoleErrors);
  console.log('Failed APIs:', failedApis.length, failedApis);
  console.log('DOM undefined:', hasUndef, 'DOM NaN:', hasNaN);

  if (consoleErrors.length || failedApis.length || hasUndef || hasNaN) {
    process.exit(1);
  }
  console.log('SUITE 6 ANTI-CHEATING PLAYWRIGHT GUI AUDIT PASSED!');
})();
