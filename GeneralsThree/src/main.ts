// GeneralsThree entrypoint: supports live `generals-three-bridge`, offline
// exported scene packs (`?pack=<url>`), `generals.frame_trace.v2` replay
// (`?trace=sample` or drag-and-drop JSON), optional `WebGPURenderer`
// (`?backend=webgpu`), and procedural offline prototype mode (`?demo=1`).

import './styles.css';
import { BattleAudio } from './audio/BattleAudio.ts';
import { actionLabel, hasCommandOffer, targetedCommand } from './ui/CommandPanel.ts';
import { Vector3 } from 'three';
import { combatPreview, EFFECTS, type PreviewKind } from './protocol/CombatPreview.ts';
import { openingFocus } from './camera/OpeningView.ts';
import { InputManager } from './input/InputManager.ts';
import { EngineClient, FrameInterpolator, isOlderLiveTick, mergeLiveFrame } from './protocol/EngineClient.ts';
import { OfflineDemoProvider } from './protocol/OfflineDemoProvider.ts';
import {
  loadScenePackFromFiles,
  loadScenePackFromUrl,
  type LoadedScenePack,
} from './protocol/PackLoader.ts';
import {
  buildTraceWorld,
  createSampleFormationTrace,
  parseFrameTrace,
  TimelineController,
  type ParsedTrace,
} from './protocol/TracePlayer.ts';
import type { ClientCommand, WireAction, WireFrame, WireWorld } from './protocol/types.ts';
import type { GpuBackendPreference } from './renderer/BackendFactory.ts';
import { GeneralsRenderer } from './renderer/GeneralsRenderer.ts';
import { Hud } from './ui/Hud.ts';
import { PrototypeInspector } from './ui/PrototypeInspector.ts';
import { TimelineBar } from './ui/TimelineBar.ts';

const STRUCTURE_MODEL_MAP: Record<string, string> = {
  americabarracks: 'ABBarracks',
  americapowerplant: 'ABPwrPlant',
  americasupplycenter: 'ABSupplyCt',
  americapatriotbattery: 'ABPatriot',
  americafirebase: 'ABFireBase',
  americawarfactory: 'ABWarFact',
  americaairfield: 'ABAirfield',
  americastrategycenter: 'ABStratCtr',
  americacommandcenter: 'ABBtCmdHQ',
  americaparticlecannonuplink: 'ABPartCan',
  americadropzone: 'ABDropZone',
  chinapowerplant: 'NBPwrPlant',
  chinabarracks: 'NBBarracks',
  chinasupplycenter: 'NBSupplyCt',
  chinawarfactory: 'NBWarFact',
  chinaairfield: 'NBAirfield',
  chinapropagandacenter: 'NBPropCntr',
  chinanuclearmissilelauncher: 'NBNuke',
  chinaspeakertower: 'NBSpeaker',
  chinainternetcenter: 'NBInternet',
  glasupplystash: 'UBSupplySt',
  glabarracks: 'UBBarracks',
  glaarmsdealer: 'UBArmDeal',
  glatunnelnetwork: 'UBTunnel',
  glastingersite: 'UBStinger',
  glapalace: 'UBPalace',
  glascudstorm: 'UBScudStm',
  glablackmarket: 'UBBlkMkt',
};

function resolveStructureModelKey(templateName: string): string {
  return STRUCTURE_MODEL_MAP[templateName.trim().toLowerCase()] ?? templateName;
}

const webglCanvas = document.getElementById('webgl-canvas') as HTMLCanvasElement;
const overlayCanvas = document.getElementById('overlay-canvas') as HTMLCanvasElement;
const hudRoot = document.getElementById('hud-root') as HTMLElement;
const inspectorRoot = document.getElementById('inspector-root') as HTMLElement;
const toastRoot = document.getElementById('toast-root') as HTMLElement;

function showToast(text: string, level: 'info' | 'warn' = 'info'): void {
  const el = document.createElement('div');
  el.className = `toast${level === 'warn' ? ' warn' : ''}`;
  el.textContent = text;
  toastRoot.appendChild(el);
  window.setTimeout(() => el.remove(), 3500);
}

type AppMode = 'effects' | 'live' | 'pack' | 'trace' | 'demo';

async function bootstrap(): Promise<void> {
  const params = new URLSearchParams(window.location.search);
  const requested = params.get('backend')?.toLowerCase();
  const backendPref: GpuBackendPreference =
    requested === 'webgpu' || requested === 'webgpu-native' ? requested : 'webgl2';

  let appMode: AppMode = 'demo';
  let bridgeReachable = false;
  let currentWorld: WireWorld | null = null;
  let currentFrame: WireFrame | null = null;
  let availableMaps: string[] = [];
  let timeline: TimelineController | null = null;
  const demo = new OfflineDemoProvider();
  const interpolator = new FrameInterpolator();
  let demoTickAccum = 0;
  let liveLoad = 0;
  let pendingLive: { latest?: WireFrame } | null = null;
  let reconnecting = false;

  const client = new EngineClient({
    onFrame: (frame) => {
      if (appMode !== 'live') return;
      if (pendingLive) {
        const previous = pendingLive.latest;
        pendingLive.latest = previous?.worldRevision === frame.worldRevision ? mergeLiveFrame(previous, frame) : frame;
        return;
      }
      // A map change can fall between the HTTP snapshot and WS subscription.
      if (frame.worldRevision !== currentWorld?.worldRevision) {
        void reloadLiveWorld();
        return;
      }
      if (currentFrame && isOlderLiveTick(frame.frame, currentFrame.frame)) return;
      // rAF may coalesce several live ticks. Ingest sparse shroud updates here
      // before the following position-only frame replaces them.
      if (frame.fowGrid) renderer.fow.update(frame.fowGrid, frame.fowRevision, frame.fowShellBypass);
      if (targeting && !hasCommandOffer(frame.hud, targeting)) {
        cancelPlacement();
        showToast('Command no longer available', 'warn');
      }
      renderer.combat.history.observe(frame);
      currentFrame = frame;
      interpolator.pushFrame(frame);
    },
    onWorldChanged: () => {
      if (appMode !== 'live') return;
      void reloadLiveWorld();
    },
    onConnectionChange: (connected) => {
      if (timeline) return;
      if (connected) {
        appMode = 'live';
        hud.setModeLabel('live');
        // A restarted bridge may reuse the same world revision and object IDs.
        if (reconnecting) void reloadLiveWorld();
        reconnecting = false;
        showToast('Connected to live GeneralsRust bridge');
      } else if (appMode === 'live') {
        reconnecting = true;
        hud.setModeLabel('demo');
        showToast('Bridge disconnected — reconnecting…', 'warn');
      }
    },
    onMessage: (msg, level) => showToast(msg, level),
  });

  const renderer = await GeneralsRenderer.create(webglCanvas, overlayCanvas, client, backendPref);

  const hasRealAssets = (): boolean => bridgeReachable || appMode === 'live' || !!client.activePack;

  function sendCommand(cmd: ClientCommand): void {
    if (appMode === 'live') {
      client.sendCommand(cmd);
    } else if (appMode === 'demo') {
      demo.applyCommand(cmd);
      currentFrame = demo.nextFrame();
      interpolator.pushFrame(currentFrame);
    } else if (cmd.type === 'simControl' && timeline) {
      if (cmd.paused !== undefined) timeline.setPlaying(!cmd.paused);
      if (cmd.speed !== undefined) timeline.speed = cmd.speed;
      if (cmd.step !== undefined) timeline.step(cmd.step);
      timelineBar.sync();
    }
  }

  let targeting: WireAction | null = null;
  let pendingBuildTemplate: string | null = null;
  let pendingBuilderIds: number[] = [];

  const previewBuilding = (templateName: string): void => {
    renderer.setPlacementPreview(templateName, resolveStructureModelKey(templateName));
    renderer.updatePlacementCursor(renderer.cameraCtrl.target.clone());
    input.setPlacementArmed(true);
    showToast(`Place ${templateName.replace(/^(America|China|GLA)/, '')} — LMB confirm · RMB/Esc cancel`);
  };

  const startPlacement = (templateName: string): void => {
    // The debug hook can request placement by template. A live command strip
    // still decides whether that template is offered and by which builder.
    if (currentFrame?.hud.actions) {
      const offer = currentFrame.hud.actions.find(a => a.kind === 'build' && a.enabled && a.label === templateName);
      if (!offer || appMode !== 'live') return;
      cancelPlacement();
      targeting = offer;
      previewBuilding(templateName);
      return;
    }
    // Catalog-only hosts have no command identity to retain.
    const selected = currentFrame?.objects.filter((o) => o.selected && !o.destroyed) ?? [];
    const localPlayer = currentFrame?.localPlayerId ?? 0;
    let builders = selected
      .filter((o) => /dozer|worker/i.test(o.templateName))
      .map((o) => o.id);
    if (builders.length === 0 && currentFrame) {
      const auto = currentFrame.objects.find(
        (o) => !o.destroyed && o.ownerPlayerId === localPlayer && /dozer|worker/i.test(o.templateName),
      );
      if (auto) {
        builders = [auto.id];
        sendCommand({ type: 'select', ids: builders, additive: false });
      }
    }
    if (builders.length === 0) {
      showToast('Select a Dozer or Worker to build', 'warn');
      return;
    }
    cancelPlacement();
    pendingBuildTemplate = templateName;
    pendingBuilderIds = builders;
    previewBuilding(templateName);
  };

  const cancelPlacement = (): void => {
    targeting = null;
    renderer.overlay.setTarget(null);
    webglCanvas.style.cursor = '';
    pendingBuildTemplate = null;
    pendingBuilderIds = [];
    renderer.setPlacementPreview(null, null);
    input.setPlacementArmed(false);
  };

  const hud = new Hud(hudRoot, renderer.cameraCtrl, {
    sendCommand,
    onToggleInspector: () => inspector.toggle(),
    onToggleLab: () => toggleMode(renderer.mode === 'lab' ? 'battle' : 'lab'),
    onArmAttackMove: () => {
      input.armAttackMove();
      showToast('Attack-Move armed — left-click destination');
    },
    onResetCamera: () => {
      const base = currentFrame?.hud.localTeamBasePosition ?? currentWorld?.initialCameraPosition ?? null;
      if (base) renderer.cameraCtrl.focusAt(base[0], base[2]);
    },
    onStartPlacement: startPlacement,
    onAction: a => {
      if (appMode !== 'live') return;
      cancelPlacement();
      if (!currentFrame || !hasCommandOffer(currentFrame.hud, a)) {
        showToast('Command no longer available', 'warn');
        return;
      }
      if (a.kind === 'build') {
        targeting = a;
        previewBuilding(a.label);
        return;
      }
      if (a.target === 'none') {
        sendCommand({ type: 'action', sourceId: a.sourceId, name: a.name });
        return;
      }
      targeting = a;
      input.setPlacementArmed(true);
      webglCanvas.style.cursor = 'crosshair';
      renderer.overlay.setTarget(renderer.cameraCtrl.target, a.label);
      showToast(actionLabel(a.label) + (a.target === 'object' ? ' · Pick a unit or building' : ' · Choose target') + ' · Esc cancels');
    },
    getSelectedIds: () => currentFrame?.objects.filter((o) => o.selected).map((o) => o.id) ?? [],
    sampleHeight: (x, z) => renderer.terrain.sampleHeight(x, z),
  });
  hud.setBackendLabel(renderer.backendLabel);
  const sound = new BattleAudio(hudRoot.querySelector('#hud-sound')!);

  // Must be created AFTER `new Hud(...)` because Hud initializes `hudRoot.innerHTML`.
  const timelineBar = new TimelineBar(hudRoot, () => {
    if (appMode === 'effects' && client.activePack) void applyPack(client.activePack);
    else void exitReplay();
  }, (kind) => applyEffects(kind));

  function applyEffects(kind: PreviewKind, tick?: number): void {
    // Rehearse on an offline snapshot only. Never unshroud the live game.
    const pack = client.activePack;
    const world = pack?.world ?? demo.world;
    const base = pack?.frames.at(-1) ?? demo.nextFrame();
    cancelPlacement();
    if (renderer.mode !== 'battle') toggleMode('battle');
    if (currentWorld !== world) {
      renderer.loadWorld(world, hasRealAssets());
      currentWorld = world;
      inspector.syncLighting();
    }
    appMode = 'effects';
    const { terrain, cameraCtrl } = renderer;
    const { minX, maxX, minZ, maxZ } = terrain.worldBounds;
    const demolition = kind === 'nuke' || kind === 'explosion';
    const [x, z] = !pack ? (demolition ? [296, 491] : [360, 505])
      : /tournament.?desert/i.test(world.mapName)
        ? (demolition ? [1330, 1310] : kind === 'radiation' ? [1246, 1292] : [1340, 1360])
      : /lone.?eagle/i.test(world.mapName) ? [2620, 800] : [(minX + maxX) / 2, (minZ + maxZ) / 2];
    const height = (x: number, z: number) => terrain.sampleHeight(x, z);
    const frames = combatPreview(kind, base, new Vector3(x, height(x, z), z), height, pack?.manifest.models);
    timeline = new TimelineController({ kind: 'pack', label: 'Combat preview', frames });
    if (tick !== undefined && Number.isFinite(tick)) {
      timeline.seek(tick);
      timeline.setPlaying(false);
    }
    renderer.vfx.resetEffects();
    renderer.combat.history.reset(frames);
    renderer.fow.reset();
    renderer.post.settings.bwMode = false;
    currentFrame = timeline.sample().frame;
    interpolator.reset();
    interpolator.pushFrame(currentFrame);
    const wide = kind === 'nuke' || kind === 'missile';
    if (!pack) {
      // The small procedural map ends just beyond the river valley.
      renderer.lighting.fogEnd = 875;
      renderer.applyLightingSettings();
      inspector.syncLighting();
    }
    cameraCtrl.yaw = !pack ? (kind === 'nuke' ? -0.39 : -0.18) : wide ? 0.1 : 0.23;
    cameraCtrl.pitch = kind === 'nuke' ? (pack ? 0.45 : 0.55) : wide ? 0.56 : 0.68;
    cameraCtrl.distance = { nuke: 610, missile: 545, explosion: 420, radiation: 286, toxin: 650 }[kind];
    if (!pack && kind === 'nuke') {
      // Look along the valley so the far edge of the demo map stays out of view.
      cameraCtrl.focusAt(x - Math.sin(cameraCtrl.yaw) * 97, z - Math.cos(cameraCtrl.yaw) * 97);
    } else {
      cameraCtrl.focusAt(x - (kind === 'missile' ? 60 : 0), z - (kind === 'nuke' ? 134 : wide ? 72 : 15));
    }
    hud.minimap.setBounds(terrain.worldBounds);
    hud.setMapName(world.mapName);
    hud.setMaps([], world.mapPath);
    hud.setModeLabel('effects');
    hud.setReplayActive(true);
    timelineBar.attach(timeline, kind);
    inspector.setOpen(false);
  }

  async function applyTrace(trace: ParsedTrace): Promise<void> {
    cancelPlacement();
    client.setActivePack(null);
    appMode = 'trace';
    timeline = new TimelineController({ kind: 'trace', label: trace.scenario, trace });
    const world = buildTraceWorld(trace);
    currentWorld = world;
    interpolator.reset();
    renderer.loadWorld(world, hasRealAssets());
    inspector.syncLighting();
    hud.minimap.setBounds(renderer.terrain.worldBounds);
    hud.setMapName(world.mapName);
    hud.setMaps([], world.mapPath);
    hud.setModeLabel('trace');
    hud.setReplayActive(true);
    timelineBar.attach(timeline);
    const { frame } = timeline.sample();
    currentFrame = frame;
    interpolator.pushFrame(frame);
    if (world.initialCameraPosition) {
      renderer.cameraCtrl.focusAt(world.initialCameraPosition[0], world.initialCameraPosition[2]);
    }
    showToast(`Loaded trace: ${trace.scenario} (${trace.frames.length} frames)`);
  }

  async function applyPack(pack: LoadedScenePack): Promise<void> {
    cancelPlacement();
    client.setActivePack(pack);
    appMode = 'pack';
    timeline = new TimelineController({
      kind: 'pack',
      label: `Pack: ${pack.manifest.mapName}`,
      frames: pack.frames,
    });
    currentWorld = pack.world;
    interpolator.reset();
    const { frame } = timeline.sample();
    renderer.loadWorld(pack.world, true, openingFocus(pack.world, frame));
    renderer.combat.history.reset(pack.frames);
    inspector.syncLighting();
    hud.minimap.setBounds(renderer.terrain.worldBounds);
    hud.setMapName(pack.manifest.mapName);
    hud.setMaps([], pack.manifest.mapPath);
    hud.setModeLabel('pack');
    hud.setReplayActive(true);
    timelineBar.attach(timeline);
    currentFrame = frame;
    interpolator.pushFrame(frame);
    showToast(
      `Loaded offline pack: ${pack.manifest.mapName} (${pack.manifest.frameCount}f, ${pack.manifest.models.length} models)`,
    );
  }

  async function loadTraceFile(file: File): Promise<void> {
    try {
      const json = JSON.parse(await file.text()) as unknown;
      const parsed = parseFrameTrace(json);
      await applyTrace(parsed);
    } catch (err) {
      showToast(`Invalid trace: ${String(err)}`, 'warn');
    }
  }

  async function loadPackUrl(url: string): Promise<void> {
    try {
      const pack = await loadScenePackFromUrl(url);
      await applyPack(pack);
    } catch (err) {
      showToast(`Failed loading pack: ${String(err)}`, 'warn');
    }
  }

  async function loadPackFolder(files: FileList): Promise<void> {
    try {
      const pack = await loadScenePackFromFiles(files);
      await applyPack(pack);
    } catch (err) {
      showToast(`Failed opening pack folder: ${String(err)}`, 'warn');
    }
  }

  async function exitReplay(): Promise<void> {
    const exiting = timeline;
    const reachable = await client.probe();
    if (exiting !== timeline) return;
    if (reachable) {
      await reloadLiveWorld(exiting);
      if (!timeline) client.connectWs();
      return;
    }
    clearReplay();
    activateDemo();
  }

  function clearReplay(): void {
    timeline = null;
    timelineBar.attach(null);
    hud.setReplayActive(false);
    client.setActivePack(null);
  }

  const inspector = new PrototypeInspector(
    inspectorRoot,
    renderer,
    client,
    (mode) => toggleMode(mode),
    {
      onPreviewEffects: () => applyEffects('nuke'),
      onLoadTraceFile: (file) => void loadTraceFile(file),
      onLoadSampleTrace: () => void applyTrace(createSampleFormationTrace()),
      onLoadPackFolder: (files) => void loadPackFolder(files),
      onLoadLocalPack: () => void loadPackUrl('/.local/packs/lone-eagle'),
      onRunBenchmark: async () => {
        const report = await renderer.perf.startBenchmark(180);
        return JSON.stringify(report, null, 2);
      },
    },
  );

  function toggleMode(mode: 'battle' | 'lab'): void {
    cancelPlacement();
    renderer.setMode(mode);
    hud.setLabActive(mode === 'lab');
    if (mode === 'lab') {
      inspector.setOpen(true);
      if (inspector.currentTab !== 'lab') {
        inspector.selectTab('lab');
      }
    }
  }

  const input = new InputManager(webglCanvas, renderer.cameraCtrl, {
    getObjects: () => currentFrame?.objects ?? [],
    getSelectedIds: () => currentFrame?.objects.filter((o) => o.selected).map((o) => o.id) ?? [],
    getLocalPlayerId: () => currentFrame?.localPlayerId ?? 0,
    getBasePosition: () => currentFrame?.hud.localTeamBasePosition ?? currentWorld?.initialCameraPosition ?? null,
    pickTerrain: (nx, ny) => renderer.terrain.pick(nx, ny, renderer.camera),
    sendCommand,
    onDragRectChange: (rect) => renderer.overlay.setDragRect(rect),
    onOrderPing: (pos, kind) => renderer.overlay.addOrderPing(pos, kind),
    onHoverChange: (id) => {
      renderer.entities.setHoveredId(id);
      renderer.overlay.setHoveredId(id);
    },
    onToggleInspector: () => inspector.toggle(),
    onTogglePause: () => {
      if (timeline) {
        timeline.setPlaying(!timeline.playing);
        timelineBar.sync();
      } else {
        const paused = currentFrame?.simPaused ?? false;
        sendCommand({ type: 'simControl', paused: !paused });
      }
    },
    onPlacementMove: (pos) => {
      if (targeting && targeting.kind !== 'build') renderer.overlay.setTarget(pos, targeting.label);
      else renderer.updatePlacementCursor(pos);
    },
    onPlacementConfirm: (pos, object) => {
      if (targeting) {
        const dest: [number, number, number] = [pos.x, pos.y, pos.z];
        const command = targetedCommand(targeting, dest, object?.id);
        if (!command) {
          showToast('Pick a visible unit or building', 'warn');
          return;
        }
        sendCommand(command);
        renderer.overlay.addOrderPing(dest, targeting.kind === 'build' || /rally/i.test(targeting.name) ? 'move' : 'attack');
      } else if (pendingBuildTemplate && pendingBuilderIds.length > 0) {
        const dest: [number, number, number] = [pos.x, pos.y, pos.z];
        sendCommand({
          type: 'buildStructure',
          builderIds: pendingBuilderIds,
          templateName: pendingBuildTemplate,
          location: dest,
        });
        renderer.overlay.addOrderPing(dest, 'move');
        showToast(`Constructing ${pendingBuildTemplate.replace(/^(America|China|GLA)/, '')}`);
      }
      cancelPlacement();
    },
    onPlacementCancel: () => cancelPlacement(),
  });

  async function reloadLiveWorld(exiting: TimelineController | null = null): Promise<void> {
    cancelPlacement();
    const request = ++liveLoad;
    const pending: { latest?: WireFrame } = {};
    pendingLive = pending;
    try {
      let world = await client.fetchWorld();
      let frame = await client.fetchFrame();
      if (world.worldRevision !== frame.worldRevision) {
        world = await client.fetchWorld();
        frame = await client.fetchFrame();
      }
      // Demo and live sessions can have the same world revision. Keep the
      // replay active until both live snapshots are ready to swap together.
      if (request !== liveLoad || timeline !== exiting || (!exiting && appMode !== 'live')) return;
      if (world.worldRevision !== frame.worldRevision) {
        throw new Error('Map changed while loading the live frame.');
      }
      if (pending.latest) frame = mergeLiveFrame(frame, pending.latest);
      if (exiting) {
        clearReplay();
        appMode = 'live';
        hud.setModeLabel('live');
      }
      currentWorld = world;
      interpolator.reset();
      renderer.loadWorld(world, true, openingFocus(world, frame));
      renderer.fow.update(frame.fowGrid, frame.fowRevision, frame.fowShellBypass);
      currentFrame = frame;
      interpolator.pushFrame(frame);
      pendingLive = null;
      inspector.syncLighting();
      hud.minimap.setBounds(renderer.terrain.worldBounds);
      hud.setMapName(world.mapName || world.mapPath);
      if (availableMaps.length === 0) {
        availableMaps = await client.fetchMaps();
      }
      if (request === liveLoad && currentWorld === world) hud.setMaps(availableMaps, world.mapPath);
    } catch (err) {
      if (request === liveLoad) showToast(`Failed loading world: ${String(err)}`, 'warn');
    } finally {
      if (request === liveLoad) pendingLive = null;
    }
  }

  function activateDemo(): void {
    appMode = 'demo';
    hud.setModeLabel('demo');
    hud.setReplayActive(false);
    currentWorld = demo.world;
    interpolator.reset();
    renderer.loadWorld(demo.world, bridgeReachable);
    inspector.syncLighting();
    hud.minimap.setBounds(renderer.terrain.worldBounds);
    hud.setMapName(demo.world.mapName);
    hud.setMaps([], demo.world.mapPath);
    currentFrame = demo.nextFrame();
    renderer.fow.update(currentFrame.fowGrid, currentFrame.fowRevision, currentFrame.fowShellBypass);
    interpolator.pushFrame(currentFrame);
  }

  // Drag-and-drop `generals.frame_trace.v2` JSON directly onto the viewport.
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => {
    e.preventDefault();
    const file = e.dataTransfer?.files?.[0];
    if (file && file.name.toLowerCase().endsWith('.json')) {
      void loadTraceFile(file);
    }
  });

  window.addEventListener('resize', () => {
    renderer.resize(window.innerWidth, window.innerHeight);
  });

  let lastTime = performance.now();
  let simTime = 0;
  let perfRefresh = 0;

  function animate(now: number): void {
    const frameMs = Math.max(1, now - lastTime);
    const dt = Math.min(0.05, frameMs / 1000);
    lastTime = now;

    let overrideAlpha: number | undefined;
    if (timeline && renderer.mode === 'battle') {
      // Keep replay on the 30 Hz simulation clock even when drawing takes
      // more than 50 ms. Ignore long pauses caused by a suspended tab.
      timeline.advance(frameMs < 250 ? frameMs / 1000 : dt);
      const sampled = timeline.sample();
      currentFrame = sampled.frame;
      if (timeline.source.kind === 'pack') {
        interpolator.setReplayPair(sampled.frame, sampled.nextFrame);
        overrideAlpha = sampled.alpha;
      } else {
        interpolator.reset();
        overrideAlpha = 1;
      }
      timelineBar.sync();
    } else if (appMode === 'demo' && currentWorld === demo.world && renderer.mode === 'battle') {
      demoTickAccum += dt;
      if (demoTickAccum >= 1 / 30) {
        demoTickAccum %= 1 / 30;
        currentFrame = demo.nextFrame();
        interpolator.pushFrame(currentFrame);
      }
    }

    if (renderer.mode === 'battle' && timeline) {
      simTime = timeline.tick / 30;
    } else if (!currentFrame?.simPaused) {
      simTime += dt * (currentFrame?.simSpeed ?? 1);
    }
    const animationTime = renderer.mode === 'lab' ? now / 1000 : simTime;
    renderer.renderFrame(dt, animationTime, currentFrame, interpolator, hasRealAssets(), overrideAlpha, frameMs, timeline?.tick);
    sound.update(renderer.mode === 'battle' ? currentFrame : null, renderer.combat, renderer.camera);
    hud.update(currentFrame, renderer.stats, renderer.terrain.minimapCanvas, {
      canvas: renderer.fow.shroudCanvas,
      bounds: renderer.fow.shroudGridBounds,
      enabled: renderer.fow.uniforms.uShroudActive.value > 0,
    });
    perfRefresh += dt;
    if (perfRefresh >= 0.25) {
      perfRefresh = 0;
      inspector.updatePerf();
      hud.setBackendLabel(renderer.backendLabel);
    }

    window.requestAnimationFrame(animate);
  }

  // Expose quick debug hook for prototyping & automated browser inspection.
  (window as unknown as Record<string, unknown>).__generalsThree = {
    renderer,
    client,
    getMode: () => appMode,
    getBackend: () => renderer.backendLabel,
    getWorld: () => currentWorld,
    getFrame: () => currentFrame,
    isLive: () => appMode === 'live',
    toggleInspector: () => inspector.toggle(),
    openLab: () => toggleMode('lab'),
    openBattle: () => toggleMode('battle'),
    inspectModel: (name: string) => inspector.inspectModel(name),
    loadTrace: (json: unknown) => applyTrace(parseFrameTrace(json)),
    previewEffects: applyEffects,
    loadSampleTrace: () => applyTrace(createSampleFormationTrace()),
    loadPackUrl: (url: string) => loadPackUrl(url),
    exitReplay: () => exitReplay(),
    runBenchmark: (frames = 180) => renderer.perf.startBenchmark(frames),
    getPerfSummary: () => renderer.lastPerf,
    startPlacement: (tpl: string) => startPlacement(tpl),
    cancelPlacement: () => cancelPlacement(),
  };

  window.requestAnimationFrame(animate);

  const packParam = params.get('pack');
  const traceParam = params.get('trace');
  const forceDemo = params.get('demo') === '1';

  // A self-contained pack must never queue live assets during startup.
  bridgeReachable = !packParam && await client.probe();

  const effect = EFFECTS.find(kind => kind === params.get('effects'));
  if (effect) {
    if (packParam) await loadPackUrl(packParam);
    applyEffects(effect, params.has('tick') ? Number(params.get('tick')) : undefined);
  } else if (packParam) {
    await loadPackUrl(packParam);
    if (!currentWorld) activateDemo();
  } else if (traceParam === 'sample') {
    await applyTrace(createSampleFormationTrace());
  } else if (!forceDemo) {
    if (bridgeReachable) {
      appMode = 'live';
      hud.setModeLabel('live');
      await reloadLiveWorld();
      client.connectWs();
      return;
    }
    // Automatically reuse the local exported retail Zero Hour pack when no Rust bridge is running.
    try {
      const head = await fetch('/.local/packs/lone-eagle/manifest.json', { cache: 'no-store' });
      if (head.ok && head.headers.get('content-type')?.includes('application/json')) {
        await loadPackUrl('/.local/packs/lone-eagle');
        if (currentWorld) return;
      }
    } catch {
      // Fall through to procedural demo mode.
    }
    activateDemo();
    showToast('Offline prototype mode — start `npm run bridge` or export a retail pack');
  } else {
    activateDemo();
    showToast(`Offline demo mode (${renderer.backendLabel})`);
  }
}

void bootstrap();
