import { test, expect, type Page } from '@playwright/test';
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
test.afterEach(async ({ page }) => {
  if (!page.isClosed()) await page.unrouteAll({ behavior: 'wait' });
});
async function practice(page: Page) {
  await page.getByRole('button', { name: /Open practice controller/ }).click();
  await expect(page.getByRole('heading', { name: 'In your control.' })).toBeVisible();
}
async function consent(page: Page) {
  await page.getByRole('dialog').getByRole('checkbox').check();
  await page.getByRole('button', { name: 'Confirm & continue' }).click();
}
async function enable(page: Page) {
  await page.getByRole('button', { name: 'Enable motor control', exact: true }).click();
  await consent(page);
  await expect(page.getByRole('button', { name: 'Confirm observed arming' })).toBeVisible();
  await page.waitForTimeout(3100);
  await page.getByRole('button', { name: 'Confirm observed arming' }).click();
  await consent(page);
  await expect(page.getByLabel('Throttle percentage')).toBeEnabled();
}
async function snapshot(page: Page) {
  return page.evaluate(async () => {
    const r = await fetch('http://127.0.0.1:1431', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ command: 'snapshot', args: {} }),
    });
    return (await r.json()).value;
  });
}
test('two screens, simple setup and screenshot', async ({ page }) => {
  await expect(
    page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button'),
  ).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'Controller', exact: true })).toBeDisabled();
  await page.route('http://127.0.0.1:1431/', async (route) => {
    const body = route.request().postDataJSON();
    if (body.command === 'ports')
      await route.fulfill({
        json: {
          ok: true,
          value: [
            {
              name: '/dev/cu.usbserial-0001',
              label: 'CP2102 USB to UART Bridge',
              likely_esp32: true,
            },
          ],
        },
      });
    else await route.continue();
  });
  await page.getByRole('button', { name: /Refresh/ }).click();
  await expect(page.getByLabel('Device', { exact: true })).toHaveValue('/dev/cu.usbserial-0001');
  await expect(page.getByRole('button', { name: 'Connect', exact: true })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Build & Flash', exact: true })).toBeEnabled();
  await page.screenshot({
    path: '../docs/screenshots/rc-setup.png',
    fullPage: true,
    animations: 'disabled',
  });
  await page.getByRole('button', { name: 'Build & Flash', exact: true }).click();
  await expect(page.getByRole('dialog')).toContainText('Disconnect the ESC battery');
  await expect(page.getByRole('button', { name: 'Confirm & continue' })).toBeDisabled();
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
});
test('compatible controller opens Control without a questionnaire and stays disabled', async ({
  page,
}) => {
  await practice(page);
  await expect(page.getByLabel('Throttle percentage')).toBeDisabled();
  await expect(page.getByRole('button', { name: '■ STOP', exact: true })).toBeVisible();
  const s = await snapshot(page);
  expect(s.device.telemetry.signal).toBe(false);
  expect(s.device.telemetry.state).toBe('Disarmed');
  await expect(page.getByText('Evidence reference')).toHaveCount(0);
});
test('full simulation throttle, presets, fine adjustment, direct entry and screenshot', async ({
  page,
}) => {
  await practice(page);
  await enable(page);
  for (const value of [0, 1, 10, 25, 50, 100]) {
    await page.getByRole('button', { name: `${value}%`, exact: true }).click();
    await expect
      .poll(async () => (await snapshot(page)).device.telemetry.pulse_us)
      .toBe(value === 0 ? 1000 : Math.round(1216 + (36 * (value - 1)) / 99));
  }
  await page.getByLabel('Throttle percentage').fill('37');
  await page.getByLabel('Throttle percentage').press('Tab');
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1229);
  await page.getByRole('button', { name: 'Increase throttle' }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1229);
  await page.getByRole('button', { name: 'Decrease throttle' }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1229);
  await page.setViewportSize({ width: 1440, height: 1450 });
  await page.screenshot({
    path: '../docs/screenshots/rc-control.png',
    fullPage: true,
    animations: 'disabled',
  });
});
test('zero, disabled signal and STOP recovery are distinct and never resume throttle', async ({
  page,
}) => {
  await practice(page);
  await enable(page);
  await page.getByRole('button', { name: '10%', exact: true }).click();
  await page.getByRole('button', { name: '0%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1000);
  expect((await snapshot(page)).device.telemetry.signal).toBe(true);
  await page.getByRole('button', { name: 'Disable motor control', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.signal).toBe(false);
  await page.getByRole('button', { name: '■ STOP', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Recover STOP / fault' })).toBeVisible();
  await page.getByRole('button', { name: 'Recover STOP / fault' }).click();
  await consent(page);
  await expect(
    page.getByRole('button', { name: 'Enable motor control', exact: true }),
  ).toBeVisible();
  const s = await snapshot(page);
  expect(s.device.telemetry.signal).toBe(false);
  expect(s.device.telemetry.pulse_us).toBe(1000);
  await expect(page.getByLabel('Throttle percentage')).toBeDisabled();
});
test('advanced settings apply save defaults and restore on restart without output', async ({
  page,
  request,
}) => {
  await practice(page);
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await page.getByText('Advanced setup', { exact: false }).first().click();
  await page.getByLabel('Arming dwell · ms', { exact: true }).fill('500');
  await page.getByRole('button', { name: 'Apply settings', exact: true }).click();
  await expect
    .poll(async () => (await snapshot(page)).device.telemetry.config.arming_duration_ms)
    .toBe(500);
  await page.getByLabel('Settings name').fill('My RC settings');
  await page.getByRole('button', { name: 'Save settings', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Settings saved' })).toBeVisible();
  await page.getByRole('button', { name: 'Restore defaults', exact: true }).click();
  await expect(page.getByLabel('Arming dwell · ms', { exact: true })).toHaveValue('3000');
  await request.post('http://127.0.0.1:1431', { data: { command: 'restart_test', args: {} } });
  await page.reload();
  await expect(page.getByRole('heading', { name: 'In your control.' })).toBeVisible();
  await expect
    .poll(async () => (await snapshot(page)).device.telemetry.config.arming_duration_ms)
    .toBe(500);
  expect((await snapshot(page)).device.telemetry.signal).toBe(false);
});
test('physical percentage ceiling is explained and never silently clipped or sent', async ({
  page,
}) => {
  await practice(page);
  await enable(page);
  let throttleCommands = 0;
  await page.route('http://127.0.0.1:1431/', async (route) => {
    const body = route.request().postDataJSON();
    if (body.command === 'transmitter_control' && body.args.action.type === 'set_throttle')
      throttleCommands++;
    const response = await route.fetch();
    const r = await response.json();
    if (body.command === 'snapshot') {
      r.value.device.simulated = false;
      r.value.device.device.simulated = false;
      r.value.device.telemetry.config.test_max = 1100;
    }
    await route.fulfill({ response, json: r });
  });
  await expect(page.getByText(/Physical commands currently limited/)).toBeVisible();
  await page.getByRole('button', { name: '25%', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('1225');
  await expect(page.getByRole('alert')).toContainText('Command not sent');
  expect(throttleCommands).toBe(0);
  expect((await snapshot(page)).device.telemetry.pulse_us).toBe(1000);
});
test('optional audio has no authority and diagnostic errors filter remains exact', async ({
  page,
}) => {
  await practice(page);
  await page.getByRole('button', { name: 'Load practice recording' }).click();
  await expect(
    page.getByRole('button', { name: 'Enable motor control', exact: true }),
  ).toBeEnabled();
  await expect(page.getByText('Beeping', { exact: true })).toBeVisible({ timeout: 20000 });
  expect((await snapshot(page)).device.telemetry.signal).toBe(false);
  await page.getByText('Advanced diagnostics', { exact: false }).first().click();
  await page.getByLabel('Errors only', { exact: true }).check();
  await page.getByLabel('Full protocol logs', { exact: true }).check();
  await expect(page.getByLabel('Diagnostic events')).not.toContainText('heartbeat');
});
test('calibration is separate, practice-only and never starts from normal Enable', async ({
  page,
}) => {
  await practice(page);
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await page.getByText('Advanced setup', { exact: false }).first().click();
  await page.getByText('Throttle endpoint calibration', { exact: true }).click();
  await expect(
    page.getByRole('button', { name: 'Physical calibration unavailable' }),
  ).toBeDisabled();
  await page.getByRole('button', { name: 'Practice calibration' }).click();
  await expect(page.getByRole('dialog')).toContainText('simulation only');
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  expect((await snapshot(page)).device.telemetry.state).toBe('Disarmed');
});
test('disconnect locks controls and incompatible firmware stays in Setup', async ({ page }) => {
  await practice(page);
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await page.getByRole('button', { name: 'Disconnect', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Controller', exact: true })).toBeDisabled();
  await page.evaluate(async () => {
    await fetch('http://127.0.0.1:1431', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ command: 'connect', args: { target: 'simulator-mismatch' } }),
    });
  });
  await expect(page.getByRole('button', { name: 'Controller', exact: true })).toBeDisabled();
  await expect(
    page.getByRole('heading', { name: 'Your controller, ready when you are.' }),
  ).toBeVisible();
});

test('reloading the transmitter cannot retain an active command or auto-enable', async ({
  page,
}) => {
  await practice(page);
  await enable(page);
  await page.getByRole('button', { name: '25%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1225);
  await page.reload();
  await expect(page.getByRole('button', { name: 'Recover STOP / fault' })).toBeVisible();
  await expect(page.getByLabel('Throttle percentage')).toBeDisabled();
  expect((await snapshot(page)).device.telemetry.pulse_us).toBe(1000);
});

test('cleared numeric configuration is rejected without changing controller settings', async ({
  page,
}) => {
  await practice(page);
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await page.getByText('Advanced setup', { exact: false }).first().click();
  await page.getByLabel('Maximum pulse · µs', { exact: true }).fill('');
  await page.getByRole('button', { name: 'Apply settings', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Maximum pulse must be a whole');
  expect((await snapshot(page)).device.telemetry.config.max).toBe(2000);
});

test('emergency STOP remains reachable inside a confirmation dialog', async ({ page }) => {
  await practice(page);
  await enable(page);
  await page.getByRole('button', { name: '10%', exact: true }).click();
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page
    .getByRole('dialog')
    .getByRole('button', { name: 'Emergency STOP', exact: true })
    .click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Recover STOP / fault' })).toBeVisible();
  expect((await snapshot(page)).device.telemetry.pulse_us).toBe(1000);
});

test('lost connection with stale running telemetry disables all control and allows Setup', async ({
  page,
}) => {
  await practice(page);
  await enable(page);
  await page.route('http://127.0.0.1:1431/', async (route) => {
    const body = route.request().postDataJSON();
    const response = await route.fetch();
    const result = await response.json();
    if (body.command === 'snapshot') {
      result.value.device.connected = false;
      result.value.device.telemetry.state = 'Running';
      result.value.device.telemetry.signal = true;
    }
    await route.fulfill({ response, json: result });
  });
  await expect(page.getByLabel('Throttle percentage')).toBeDisabled();
  await expect(page.getByRole('button', { name: '100%', exact: true })).toBeDisabled();
  await expect(page.getByText('Signal state unavailable', { exact: false })).toBeVisible();
  await page.getByRole('button', { name: 'Reconnect in Setup', exact: true }).click();
  await expect(
    page.getByRole('heading', { name: 'Your controller, ready when you are.' }),
  ).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('explicit motor range stays disarmed and enables the requested endpoints', async ({
  page,
}) => {
  await practice(page);
  await page.getByRole('navigation').getByRole('button', { name: 'Setup', exact: true }).click();
  await page.getByText('Advanced setup', { exact: false }).first().click();
  await page.getByRole('button', { name: 'Apply motor range', exact: false }).click();
  await consent(page);
  await expect.poll(async () => (await snapshot(page)).device.telemetry.config.test_max).toBe(1252);
  expect((await snapshot(page)).device.telemetry.signal).toBe(false);
  await page.getByRole('button', { name: 'Controller', exact: true }).click();
  await enable(page);
  await page.getByRole('button', { name: '1%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1216);
  const slider = page.locator('#throttle');
  const box = await slider.boundingBox();
  if (!box) throw new Error('Slider missing');
  await slider.click({ position: { x: box.width - 1, y: box.height / 2 } });
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1252);
  await page.getByRole('button', { name: '0%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1000);
});

test('normal Enable grants the motor range without a separate Setup action', async ({ page }) => {
  await practice(page);
  expect((await snapshot(page)).device.telemetry.config.test_max).toBe(1100);
  await page.getByRole('button', { name: 'Enable motor control', exact: true }).click();
  await expect(page.getByRole('dialog')).toContainText('1000–1252');
  await consent(page);
  await expect.poll(async () => (await snapshot(page)).device.telemetry.config.test_max).toBe(1252);
  await expect(page.getByLabel('Throttle percentage')).toBeDisabled();
  await page.waitForTimeout(3100);
  await page.getByRole('button', { name: 'Confirm observed arming' }).click();
  await consent(page);
  await page.getByRole('button', { name: '1%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1216);
  await page.getByRole('button', { name: '100%', exact: true }).click();
  await expect.poll(async () => (await snapshot(page)).device.telemetry.pulse_us).toBe(1252);
});

test('sensor identification never invents evidence in practice mode', async ({ page }) => {
  await practice(page);
  await page.getByText('Advanced diagnostics', { exact: false }).first().click();
  await page.getByText('GY-91 sensor · live motion', { exact: true }).click();
  await page.getByLabel('ESC battery is physically disconnected', { exact: true }).check();
  await expect(page.getByRole('button', { name: 'Check sensor', exact: true })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Start readings', exact: true })).toBeDisabled();
  await expect(
    page.getByText('Simulation supplies no sensor measurements.', { exact: false }),
  ).toBeVisible();
  expect((await snapshot(page)).device.telemetry.signal).toBe(false);
  await page.screenshot({ path: '../docs/screenshots/gy91-diagnostics.png', fullPage: true });
});

test('motion chart renders test fixtures, marks stale values and stops when hidden', async ({
  page,
}) => {
  await practice(page);
  // Browser-only transport fixture, never sensor evidence or a simulator measurement source.
  let listening = false;
  let stops = 0;
  let stamp = 1000;
  let acceleration = 0.25;
  await page.route('http://127.0.0.1:1431/', async (route) => {
    const request = route.request().postDataJSON();
    if (request.command === 'gy91_listen') {
      listening = request.args.enabled;
      if (!listening) stops++;
      await route.fulfill({ json: { ok: true, value: null } });
      return;
    }
    const response = await route.fetch();
    const body = await response.json();
    if (request.command === 'snapshot' && body.ok) {
      const device = body.value.device;
      device.simulated = false;
      device.device.features.push('gy91-probe-gpio21-22-v1');
      device.gy91 = {
        timestamp_ms: stamp,
        active: false,
        listening,
        message: 'Browser test fixture — no physical measurement',
        results: [],
        motion: {
          timestamp_ms: stamp,
          acceleration_g: [acceleration, -0.5, 1],
          angular_velocity_dps: [10, -20, 0],
          die_temperature_c: 25,
        },
      };
    }
    await route.fulfill({ json: body });
  });
  await page.getByText('Advanced diagnostics', { exact: false }).first().click();
  await page.getByText('GY-91 sensor · live motion', { exact: true }).click();
  await page.getByLabel('ESC battery is physically disconnected', { exact: true }).check();
  const start = page.getByRole('button', { name: 'Start readings', exact: true });
  await expect(start).toBeEnabled();
  await start.click();
  stamp += 100;
  await expect(page.getByText('Live readings', { exact: true })).toBeVisible();
  await expect(page.getByRole('cell', { name: '0.250', exact: true })).toBeVisible();
  await expect(
    page.getByRole('img', { name: 'Acceleration over time for X, Y and Z axes' }),
  ).toBeVisible();
  stamp += 1000;
  acceleration = 0.75;
  await expect(page.getByRole('cell', { name: '0.750', exact: true })).toBeVisible();
  await page.screenshot({ path: '../docs/screenshots/gy91-motion-fixture.png', fullPage: true });
  await expect(page.getByText('Waiting for fresh readings…', { exact: true })).toBeVisible({
    timeout: 5000,
  });
  await page.getByText('GY-91 sensor · live motion', { exact: true }).click();
  await expect.poll(() => stops).toBeGreaterThan(0);
  expect((await snapshot(page)).device.telemetry.signal).toBe(false);
});

test('device selection stays explicit when several USB controllers are listed', async ({
  page,
}) => {
  await page.route('http://127.0.0.1:1431/', async (route) => {
    const body = route.request().postDataJSON();
    if (body.command === 'ports')
      await route.fulfill({
        json: {
          ok: true,
          value: [
            {
              name: '/dev/cu.usbserial-first',
              label: 'CP2102 USB to UART Bridge',
              likely_esp32: true,
            },
            {
              name: '/dev/cu.usbserial-second',
              label: 'CP2102 USB to UART Bridge',
              likely_esp32: true,
            },
          ],
        },
      });
    else await route.continue();
  });
  await page.getByRole('button', { name: /Refresh/ }).click();
  const select = page.getByLabel('Device', { exact: true });
  await expect(select).toHaveValue('');
  await expect(page.getByRole('button', { name: 'Connect', exact: true })).toBeDisabled();
  await select.selectOption('/dev/cu.usbserial-second');
  await expect(page.getByRole('button', { name: 'Connect', exact: true })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Build & Flash', exact: true })).toBeEnabled();
  await page.getByRole('button', { name: /Refresh/ }).click();
  await expect(select).toHaveValue('/dev/cu.usbserial-second');
  expect((await snapshot(page)).device.connected).toBe(false);
});
