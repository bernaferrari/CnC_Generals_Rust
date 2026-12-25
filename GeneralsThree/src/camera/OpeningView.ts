import type { WireFrame, WireWorld } from '../protocol/types.ts';

// Some skirmish snapshots point the camera at a planned building, or report
// the centroid of a base that has already expanded beyond its starting area.
export function openingFocus(world: WireWorld, frame: WireFrame): [number, number, number] | null {
  const headquarters = frame.objects.find(o =>
    o.ownerPlayerId === frame.localPlayerId && o.isStructure && !o.destroyed &&
    !o.underConstruction && /commandcenter/i.test(o.templateName),
  );
  if (!headquarters) return world.initialCameraPosition ?? frame.hud.localTeamBasePosition;
  const [x, y, z] = headquarters.position;
  // Leave room on the approach to the building, above the command deck.
  return [x, y, z + Math.min(40, headquarters.selectionRadius * 0.4)];
}
