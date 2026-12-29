import type { CSSProperties } from "react"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { colors } from "./board"
import type { World } from "./engine"

const kinds = {
  medium: "medium tanks",
  car: "cars",
  infantry: "infantry",
  light: "light tanks",
  heavy: "heavy tanks",
}

export function Squads({
  groups,
  selected,
  choose,
}: {
  groups: World["groups"]
  selected: number
  choose: (id: number) => void
}) {
  return (
    <div>
      <div id="squad-label" className="label mb-2">
        Command squad
      </div>
      <RadioGroup
        aria-labelledby="squad-label"
        value={selected}
        onValueChange={choose}
        className="grid gap-2 min-[420px]:grid-cols-2 lg:grid-cols-1"
      >
        {groups.map((g) => (
          <RadioGroupItem
            key={g.id}
            value={g.id}
            aria-label={`Squad ${g.id + 1}, ${g.count} ${kinds[g.kind]}, ${g.length} by ${g.width}, top speed ${g.speed} units per second`}
            style={{ "--squad": colors[g.id] } as CSSProperties}
            className="min-h-14 py-2 max-sm:gap-1.5 max-sm:px-2 max-sm:text-xs"
          >
            <span className="grid size-5 shrink-0 place-items-center rounded bg-(--squad) font-mono text-xs font-bold text-black">
              {g.id + 1}
            </span>
            <span className="grid gap-0.5 text-left">
              <span>
                {g.count} {kinds[g.kind]}
              </span>
              <span className="text-muted-foreground font-mono text-[11px]">
                {g.length}×{g.width} · {g.speed} u/s
              </span>
            </span>
          </RadioGroupItem>
        ))}
      </RadioGroup>
    </div>
  )
}
