import { test, expect } from '@playwright/test';
test.beforeEach(async ({ page, request }) => {
  await request.post('http://127.0.0.1:1431', { data: { command: 'reset_test', args: {} } });
  await page.addInitScript(() => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {
        invoke: async (command: string, args: unknown) => {
          const response = await fetch('http://127.0.0.1:1431', {
            method: 'POST',
            headers: { 'content-type': 'application/json' },
            body: JSON.stringify({ command, args: args || {} }),
          });
          const result = await response.json();
          if (!result.ok) throw result.error;
          return result.value;
        },
      },
    });
  });
  await page.goto('/');
});
async function setup(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: /Try practice mode/ }).click();
  await expect(page.getByRole('button', { name: 'Continue to Configure' })).toBeEnabled();
}
async function configure(page: import('@playwright/test').Page) {
  await setup(page);
  await page.getByRole('button', { name: 'Continue to Configure' }).click();
  await page.getByRole('button', { name: 'Apply supported settings' }).click();
  await page
    .getByLabel('Observations', { exact: true })
    .fill('Reviewed the simulator; no physical evidence.');
  await page.getByLabel('Diagnostic result').selectOption('pass');
  await page.getByRole('checkbox', { name: /Unloaded motor secured/ }).check();
  await page.getByRole('button', { name: 'Save configuration', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Continue to Run' })).toBeEnabled();
}
test('full existing-simulator flow and all three screenshots', async ({ page }) => {
  await expect(page.getByRole('navigation').getByRole('button')).toHaveCount(3);
  await expect(page.getByRole('button', { name: '3 Run' })).toBeDisabled();
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/01-setup-dark.png',
    fullPage: true,
    animations: 'disabled',
  });
  await configure(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/02-configure-dark.png',
    fullPage: true,
    animations: 'disabled',
  });
  await page.getByRole('button', { name: 'Continue to Run' }).click();
  await expect(
    page.getByRole('heading', { name: 'Your motor bench, ready to control.' }),
  ).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/03-run-dark.png',
    fullPage: true,
    animations: 'disabled',
  });
  await page.getByRole('button', { name: 'Enable control', exact: true }).click();
  await page.getByRole('checkbox', { name: /I reviewed this action/ }).check();
  await page.getByRole('button', { name: 'Confirm & continue' }).click();
  await expect(page.getByRole('button', { name: 'Confirm ESC arming' })).toBeVisible();
  await page.waitForTimeout(3200);
  await page.getByRole('button', { name: 'Confirm ESC arming' }).click();
  await page.getByRole('checkbox', { name: /I reviewed this action/ }).check();
  await page.getByRole('button', { name: 'Confirm & continue' }).click();
  await expect(page.getByRole('button', { name: 'Apply command' })).toBeEnabled();
  await page.getByRole('slider').focus();
  await page.getByRole('slider').press('End');
  await page.getByRole('button', { name: 'Apply command' }).click();
  await page.getByRole('checkbox', { name: /I reviewed this action/ }).check();
  await page.getByRole('button', { name: 'Confirm & continue' }).click();
  await expect(page.locator('.command-indicator')).toContainText('100');
  await page.keyboard.press('Escape');
  await expect(page.getByText('STOP requested · control locked', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Toggle color theme' }).click();
  await expect(page.locator('.app')).toHaveAttribute('data-theme', 'light');
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/04-run-light.png',
    fullPage: true,
    animations: 'disabled',
  });
});
test('draft persistence, immediate validation and contextual diagnostics', async ({
  page,
  request,
}) => {
  await setup(page);
  await page.getByRole('button', { name: 'Continue to Configure' }).click();
  await page.getByLabel('Signal frequency · Hz').fill('0');
  await expect(page.getByText('Draft needs attention')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Apply supported settings' })).toBeDisabled();
  await page.getByLabel('Signal frequency · Hz').fill('60');
  await expect(page.getByText('Draft supported', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Save draft', exact: true }).click();
  await page.goto('about:blank');
  await request.post('http://127.0.0.1:1431', { data: { command: 'restart_test', args: {} } });
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Controller parameters' })).toBeVisible();
  await expect(page.getByLabel('Signal frequency · Hz')).toHaveValue('60');
  await expect(page.getByRole('button', { name: /3 Run/ })).toBeDisabled();
  await page.getByLabel('Motor observation').selectOption('twitching');
  await expect(page.getByText(/Twitching does not justify increasing throttle/)).toBeVisible();
  await page.getByLabel('Restricted maximum · µs').fill('1200');
  await expect(page.getByText(/workspace cannot extend physical limits/)).toBeVisible();
});
test('returning compatible profile opens Run disabled without a questionnaire', async ({
  page,
  request,
}) => {
  await configure(page);
  await page.goto('about:blank');
  await request.post('http://127.0.0.1:1431', { data: { command: 'restart_test', args: {} } });
  await page.goto('/');
  await expect(
    page.getByRole('heading', { name: 'Your motor bench, ready to control.' }),
  ).toBeVisible();
  await expect(page.getByText('Control disabled', { exact: true })).toBeVisible();
  await expect(page.getByRole('slider')).toBeDisabled();
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/05-returning-run-dark.png',
    fullPage: true,
    animations: 'disabled',
  });
  await page.getByRole('button', { name: 'Edit configuration' }).click();
  await page.getByLabel('Arming dwell · ms').fill('4000');
  await expect(page.getByRole('button', { name: /3 Run/ })).toBeDisabled();
  await page.getByRole('button', { name: 'Restore saved settings' }).click();
  await expect(page.getByLabel('Arming dwell · ms')).toHaveValue('3000');
});
test('incomplete evidence and incompatible firmware keep Run locked', async ({ page }) => {
  await setup(page);
  await page.getByRole('button', { name: 'Continue to Configure' }).click();
  await page.getByRole('button', { name: 'Apply supported settings' }).click();
  await page.getByRole('button', { name: 'Save configuration', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('successful configuration review');
  await page.getByRole('navigation').getByRole('button', { name: /Setup/ }).click();
  await page.getByText('Other devices & connection options').click();
  await page.getByLabel('Practice scenario').selectOption('simulator-mismatch');
  await page.getByRole('button', { name: 'Connect selected scenario' }).click();
  await expect(page.getByRole('alert')).toContainText('not running compatible firmware');
});

test('one compatible USB adapter is selected without exposing unrelated devices', async ({
  page,
}) => {
  await page.route('http://127.0.0.1:1431', async (route) => {
    const request = route.request();
    if (request.method() === 'POST' && request.postDataJSON().command === 'ports') {
      await route.fulfill({
        contentType: 'application/json',
        headers: { 'access-control-allow-origin': 'http://127.0.0.1:1430' },
        body: JSON.stringify({
          ok: true,
          value: [
            { name: '/dev/cu.esp32-fixture', label: 'ESP32 USB adapter', likely_esp32: true },
            { name: '/dev/tty.esp32-fixture', label: 'ESP32 USB adapter', likely_esp32: true },
            {
              name: '/dev/cu.Bluetooth-fixture',
              label: 'Unrelated Bluetooth',
              likely_esp32: false,
            },
          ],
        }),
      });
    } else await route.continue();
  });
  await page.getByRole('button', { name: /Refresh/ }).click();
  await expect(page.getByLabel('ESP32 device')).toHaveValue('/dev/cu.esp32-fixture');
  await expect(page.getByLabel('ESP32 device').locator('option')).toHaveCount(1);
  await page.getByRole('button', { name: 'Build & Flash' }).click();
  await expect(page.getByRole('button', { name: 'Confirm & continue' })).toBeDisabled();
  await page.getByRole('checkbox', { name: /I reviewed this action/ }).check();
  await expect(page.getByRole('button', { name: 'Confirm & continue' })).toBeDisabled();
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
});

test('configuration is not throttle: identical bounds, acknowledged values, defaults and export', async ({
  page,
}) => {
  await setup(page);
  await page.getByRole('button', { name: 'Continue to Configure' }).click();
  await page.getByLabel('Stop / minimum · µs', { exact: true }).fill('1400');
  await page.getByLabel('Restricted minimum · µs', { exact: true }).fill('1400');
  await page.getByLabel('Restricted maximum · µs', { exact: true }).fill('1400');
  await expect(page.locator('.effective-arming')).toContainText('1400 µs');
  await expect(page.getByRole('alert')).toContainText('minimum and maximum are identical');
  await expect(
    page.locator('label').filter({ has: page.getByLabel('Stop / minimum · µs', { exact: true }) }),
  ).toContainText('ESP32: 1000');
  await page.getByRole('button', { name: 'Apply supported settings' }).click();
  await expect(
    page.locator('label').filter({ has: page.getByLabel('Stop / minimum · µs', { exact: true }) }),
  ).toContainText('ESP32: 1400');
  await page.getByLabel('Motor observation').selectOption('twitching');
  await expect(
    page.getByRole('heading', { name: 'Motor twitches but does not rotate' }),
  ).toBeVisible();
  await expect(page.locator('.twitch-guide')).toContainText('Battery compatibility');
  await page.getByText('Commanded PWM & diagnostic logs', { exact: true }).click();
  await expect(page.locator('.signal-diagnostics')).toContainText('Disarmed');
  await expect(page.locator('.signal-diagnostics')).toContainText('Signal OFF');
  const downloadEvent = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export Diagnostics', exact: true }).click();
  const download = await downloadEvent;
  expect(download.suggestedFilename()).toBe('motor-diagnostics.json');
  const stream = await download.createReadStream();
  let report = '';
  if (stream) for await (const chunk of stream) report += chunk.toString();
  const bundle = JSON.parse(report);
  expect(bundle.draft.min).toBe(1400);
  expect(bundle.report.device.telemetry.signal).toBe(false);
  expect(bundle.report.device.history.length).toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Restore Defaults', exact: true }).click();
  await expect(page.getByLabel('Stop / minimum · µs', { exact: true })).toHaveValue('1000');
  await expect(
    page.locator('label').filter({ has: page.getByLabel('Stop / minimum · µs', { exact: true }) }),
  ).toContainText('ESP32: 1400');
});

test('local synthetic acoustics, comparison and scoped Smart Configure memory never command the motor', async ({
  page,
  request,
}) => {
  await configure(page);
  await page.getByLabel('Motor observation').selectOption('twitching');
  await page
    .getByText('Simulation · synthetic audio & automatic diagnosis', { exact: true })
    .click();
  await page.getByRole('button', { name: 'Generate synthetic audio' }).click();
  await expect(
    page.getByText(/Detected three short tones followed by one long tone/),
  ).toBeVisible();
  await page.getByLabel('Recording label', { exact: true }).fill('Synthetic startup A');
  await page.getByRole('button', { name: 'Save recording', exact: true }).click();
  await page.getByLabel('Synthetic audio fixture').selectOption('three');
  await page.getByRole('button', { name: 'Generate synthetic audio' }).click();
  await page.getByLabel('Recording label', { exact: true }).fill('Synthetic startup B');
  await page.getByRole('button', { name: 'Save recording', exact: true }).click();
  await page.getByRole('button', { name: 'Compare recordings', exact: true }).click();
  await page.getByLabel('First recording').selectOption({ index: 1 });
  await page.getByLabel('Second recording').selectOption({ index: 2 });
  await page.getByRole('button', { name: 'Compare selected recordings' }).click();
  await expect(page.getByText(/Sequences differ/)).toBeVisible();
  await page.getByRole('button', { name: 'Smart Configure', exact: true }).click();
  await expect(
    page.getByRole('heading', { name: 'Inspect all three motor phase connections' }),
  ).toBeVisible();
  await page.getByLabel('Investigation result').selectOption('supports');
  await page.getByLabel('Evidence reference', { exact: true }).fill('Synthetic fixture');
  await page
    .getByLabel('What did you find?')
    .fill('Synthetic open phase; no real motor was tested.');
  await page.getByRole('button', { name: 'Record investigation result' }).click();
  await expect(
    page.getByRole('heading', { name: 'Inspect unloaded motor for obstruction' }),
  ).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.locator('.smart-configure').screenshot({
    path: '../docs/screenshots/07-smart-assistant-dark.png',
    animations: 'disabled',
  });
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: '../docs/screenshots/06-smart-configure-dark.png',
    fullPage: true,
    animations: 'disabled',
  });
  const snapshotResponse = await request.post('http://127.0.0.1:1431', {
    data: { command: 'snapshot', args: {} },
  });
  const snapshot = (await snapshotResponse.json()).value;
  expect(snapshot.device.telemetry.signal).toBe(false);
  expect(snapshot.device.telemetry.state).toBe('Disarmed');
  await page.getByLabel('Smart Configure simulation scenario').selectOption('missing_phase');
  await page.getByRole('button', { name: 'Run automatic simulated diagnosis' }).click();
  await expect(page.getByText(/No uncompleted investigations remain/)).toBeVisible();
  await page.goto('about:blank');
  await request.post('http://127.0.0.1:1431', { data: { command: 'restart_test', args: {} } });
  await page.goto('/');
  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Configure/ })
    .click();
  await page.getByText('Previous diagnostic sessions', { exact: true }).click();
  await expect(page.getByLabel('Previous diagnostic session').locator('option')).toHaveCount(3);
});
