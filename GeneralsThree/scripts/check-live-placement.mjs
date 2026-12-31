// Isolated live test. The bridge owns the simulation and the browser drives the HUD.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { resolve } from 'node:path';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';

function listen(bridge) {
  return new Promise((accept, reject) => {
    const timeout = setTimeout(() => reject(new Error('Bridge startup timed out')), 90000);
    const lines = createInterface({ input: bridge.stderr });
    bridge.once('error', error => { clearTimeout(timeout); reject(error); });
    bridge.once('exit', code => {
      clearTimeout(timeout);
      reject(new Error('Bridge exited with code ' + code));
    });
    lines.on('line', line => {
      const port = line.match(/listening on http:\/\/127\.0\.0\.1:(\d+)/)?.[1];
      if (port) {
        clearTimeout(timeout);
        accept(port);
      } else if (/WARN|ERROR|Error:|panic/.test(line)) console.error(line.slice(0, 500));
    });
  });
}

async function check(page, origin) {
  const actions = [];
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('websocket', socket => {
    if (new URL(socket.url()).pathname !== '/ws') return;
    socket.on('framesent', ({ payload }) => {
      const msg = JSON.parse(payload);
      if (msg.type === 'action' || msg.type === 'buildStructure') actions.push(msg);
    });
  });
  await page.goto(origin + '?backend=' + backend, { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => {
    const g = window.__generalsThree;
    return g?.isLive() && g.getFrame()?.simPaused && g.renderer.entities.entityCount > 0;
  });
  const { builder, center, tick, balance } = await page.evaluate(() => {
    const frame = window.__generalsThree.getFrame();
    const owned = template => frame.objects.find(o => o.ownerPlayerId === frame.localPlayerId && o.templateName === template);
    return { builder: owned('AmericaVehicleDozer').id, center: owned('AmericaCommandCenter').id,
      tick: frame.frame, balance: frame.hud.localSupplies };
  });
  assert.equal(tick, 1);
  assert.equal(await page.evaluate(() => window.__generalsThree.getBackend()), expected);
  const plantButton = page.locator('.cameo-btn[data-kind=build]').filter({ hasText: /Power Plant/ }).first();
  const ghost = visible => page.waitForFunction(expected =>
    window.__generalsThree.renderer.scene.getObjectByName('building-placement-ghost')?.visible === expected, visible);

  async function select(id) {
    const [x, y] = await page.evaluate(id => {
      const g = window.__generalsThree;
      const r = g.renderer;
      const obj = g.getFrame().objects.find(o => o.id === id);
      r.cameraCtrl.focusAt(obj.position[0], obj.position[2]);
      const p = r.cameraCtrl.target.clone().fromArray(obj.position);
      p.y += obj.isStructure ? 12 : 6;
      p.project(r.camera);
      const rect = document.querySelector('#webgl-canvas').getBoundingClientRect();
      return [rect.left + (1 + p.x) * rect.width / 2, rect.top + (1 - p.y) * rect.height / 2];
    }, id);
    await page.mouse.click(x, y);
    await page.waitForFunction(id => window.__generalsThree.getFrame().hud.selected[0] === id, id);
  }

  async function arm() {
    await select(builder);
    await plantButton.click();
    await ghost(true);
    return page.evaluate(() => window.__generalsThree.getFrame().hud.actions.find(a =>
      a.enabled && a.kind === 'build' && a.label === 'AmericaPowerPlant'));
  }

  const offer = await arm();
  assert.equal(offer.sourceId, builder);
  assert.equal(offer.cost, 800);
  assert.equal(offer.name, 'Command_ConstructAmericaPowerPlant');
  // Selection can change via a hotkey or another command before the next tick.
  await page.evaluate(id => window.__generalsThree.client.sendCommand({ type: 'select', ids: [id] }), center);
  await ghost(false);
  await page.waitForFunction(id => window.__generalsThree.getFrame().hud.selected[0] === id, center);
  assert.equal(actions.length, 0);
  assert.deepEqual(await arm(), offer);

  // Clear, flat pad east of the starting command center on Lone Eagle.
  const point = await page.evaluate(id => {
    const g = window.__generalsThree;
    const hq = g.getFrame().objects.find(o => o.id === id);
    g.renderer.cameraCtrl.focusAt(hq.position[0] + 115, hq.position[2] - 65);
    const rect = document.querySelector('#webgl-canvas').getBoundingClientRect();
    return [rect.left + rect.width / 2, rect.top + rect.height / 2];
  }, center);
  await page.mouse.move(...point);
  await page.mouse.click(...point);
  await ghost(false);
  async function advance(step) {
    const target = await page.evaluate(step => {
      const g = window.__generalsThree;
      const end = g.getFrame().frame + step;
      g.client.sendCommand({ type: 'simControl', step });
      return end;
    }, step);
    await page.waitForFunction(t => window.__generalsThree.getFrame().frame === t, target);
  }
  await advance(1);
  assert.equal(actions.length, 1);
  const [order] = actions;
  assert.equal(order.type, 'action');
  assert.equal(order.sourceId, builder);
  assert.equal(order.name, offer.name);
  assert.ok(order.location.every(Number.isFinite));
  const site = [592.62836, 12.5, 1649.033];
  assert.ok(site.every((v, i) => Math.abs(v - order.location[i]) < 0.01));
  const result = await page.evaluate(() => {
    const f = window.__generalsThree.getFrame();
    return { plants: f.objects.filter(o => o.templateName === 'AmericaPowerPlant' && o.ownerPlayerId === f.localPlayerId)
      .map(o => ({ id: o.id, site: o.position, started: o.underConstruction })), balance: f.hud.localSupplies };
  });
  assert.equal(result.plants.length, 1, JSON.stringify({ order, result }));
  const [plant] = result.plants;
  assert.ok(plant.started);
  assert.equal(balance - result.balance, offer.cost);
  assert.ok(Math.hypot(plant.site[0] - order.location[0], plant.site[2] - order.location[2]) < 1);
  await page.waitForFunction(id => {
    const r = window.__generalsThree.renderer;
    const entity = r.entities.group.getObjectByName('entity:' + id + ':AmericaPowerPlant');
    let meshes = 0;
    entity?.children[0]?.traverseVisible(o => { if (o.isMesh) meshes++; });
    return r.entities.visiblePosition(id) && meshes > 0;
  }, plant.id);
  console.log(JSON.stringify({ tick: tick + 1, order, plant, cost: offer.cost }));
  for (let step = 0; step < 15; step++) {
    await advance(60);
    const building = await page.evaluate(id => {
      const f = window.__generalsThree.getFrame();
      return f.objects.find(o => o.id === id)?.underConstruction;
    }, plant.id);
    assert.notEqual(building, undefined);
    if (!building) break;
  }
  await page.waitForFunction(id => {
    const g = window.__generalsThree;
    const o = g.getFrame().objects.find(o => o.id === id);
    if (!o || o.underConstruction) return false;
    const entity = g.renderer.entities.group.getObjectByName('entity:' + id + ':' + o.templateName);
    return entity?.visible && entity.children[0].children.some(child => child.visible && child.name.startsWith('w3d:'));
  }, plant.id);
  // A scene entry can still be a fallback or be culled. Observe a real W3D
  // mesh after Three draws it with the game camera, excluding shadow passes.
  const draw = await page.evaluate(id => {
    const g = window.__generalsThree;
    const r = g.renderer;
    const entity = r.entities.group.getObjectByName('entity:' + id + ':AmericaPowerPlant');
    return new Promise((accept, reject) => {
      const timeout = setTimeout(() => reject(new Error('No power plant mesh drawn')), 10000);
      entity.traverseVisible(mesh => {
        if (!mesh.userData.w3dMeshName) return;
        const previous = mesh.onAfterRender;
        mesh.onAfterRender = function (...args) {
          previous.apply(this, args);
          if (args[2] !== r.camera) return;
          this.onAfterRender = previous;
          clearTimeout(timeout);
          accept({ backend: g.getBackend(), tick: g.getFrame().frame, mesh: this.userData.w3dMeshName });
        };
      });
    });
  }, plant.id);
  assert.equal(draw.backend, expected);
  // Same 60-tick sample as the native control bar regression in actions/tests.rs.
  assert.equal(draw.tick, 662);
  await select(plant.id);
  const upgrade = page.locator('.cameo-btn[data-kind=upgrade]').filter({ hasText: 'Advanced Control Rods' });
  await upgrade.click();
  await advance(1);
  const cancel = page.locator('.cameo-btn[data-kind=cancel]').filter({ hasText: 'Advanced Control Rods' });
  await cancel.waitFor();
  assert.ok(await upgrade.isDisabled());
  const money = () => page.evaluate(() => window.__generalsThree.getFrame().hud.localSupplies);
  assert.equal(await money(), result.balance - 500);
  await cancel.click();
  await advance(1);
  await cancel.waitFor({ state: 'detached' });
  assert.ok(await upgrade.isEnabled());
  assert.equal(await money(), result.balance);
  assert.deepEqual(actions.slice(1), [
    { type: 'action', sourceId: plant.id, name: 'Command_UpgradeAmericaAdvancedControlRods' },
    { type: 'action', sourceId: plant.id, name: 'queue/0/Upgrade_AmericaAdvancedControlRods' },
  ]);
  // Observe the renderer after actual browser draws. The server may finish
  // another tick before it handles pause, so check ordering across either case.
  const clock = await page.evaluate(async () => {
    const g = window.__generalsThree;
    const sample = async () => {
      await new Promise(resolve => requestAnimationFrame(resolve));
      return g.renderer.combat.time * 30;
    };
    const limit = performance.now() + 15000;
    const drawn = [];
    for (const paused of [false, true, false, true]) {
      const start = g.getFrame().frame;
      g.client.sendCommand({ type: 'simControl', paused, speed: 0.25 });
      do {
        if (performance.now() > limit) throw new Error('No response to live pause control');
        drawn.push(await sample());
      } while (g.getFrame().simPaused !== paused || (!paused && g.getFrame().frame === start));
      if (paused) {
        const frozen = await sample();
        drawn.push(frozen, await sample(), await sample());
        if (drawn.at(-1) !== frozen) throw new Error('Combat clock advanced during pause');
      }
    }
    return drawn;
  });
  assert.ok(clock.at(-1) > clock[0], JSON.stringify(clock));
  for (let i = 1; i < clock.length; i++) {
    assert.ok(clock[i] >= clock[i - 1], 'Combat clock reversed: ' + JSON.stringify(clock));
  }
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ drawsChecked: clock.length, draw, actions: actions.slice(1), balance: await money() }));
}

const backend = process.argv[3] ?? 'webgl2';
const expected = new Map([['webgl2', 'WebGL 2'], ['webgpu', 'WebGL 2 + WebGPU'], ['webgpu-native', 'WebGPU']]).get(backend);
assert.ok(expected, 'Choose webgl2, webgpu or webgpu-native');
const binary = resolve(process.argv[2] || '../GeneralsRust/target/debug/generals-three-bridge');
const bridge = spawn(binary, ['--port', '0', '--seed', '42', '--paused', '--demo-orders=false'], {
  stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, RUST_LOG: 'error,generals_three_bridge=warn,generals_three_transport::server=info' },
});
let browser, vite, page;
try {
  process.env.BRIDGE_PORT = await listen(bridge);
  vite = await createServer({ server: { host: '127.0.0.1', port: 0, open: false }, logLevel: 'error' });
  await vite.listen();
  browser = await chromium.launch(process.env.CHROME_BIN ? { executablePath: process.env.CHROME_BIN } : { channel: 'chrome' });
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.setDefaultTimeout(30000);
  await check(page, vite.resolvedUrls.local[0]);
} catch (error) {
  if (page) console.error(await page.evaluate(() => {
    const g = window.__generalsThree;
    const f = g?.getFrame();
    return { mode: g?.getMode(), frame: f?.frame, selected: f?.hud.selected, hud: document.body.innerText.slice(-350) };
  }).catch(() => null));
  throw error;
} finally {
  try {
    await browser?.close();
    await vite?.close();
  } finally {
    bridge.kill();
  }
}
