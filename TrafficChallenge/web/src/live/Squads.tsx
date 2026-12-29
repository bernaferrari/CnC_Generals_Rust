import type { CSSProperties } from "react"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { colors } from "./board"
import type { World } from "./engine"

const kinds = ["tanks", "cars", "infantry"]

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
        className="grid grid-cols-2 gap-2 lg:grid-cols-1"
      >
        {groups.map((g) => (
          <RadioGroupItem
            key={g.id}
            value={g.id}
            aria-label={`Squad ${g.id + 1}, ${g.count} ${kinds[g.kind]}`}
            style={{ "--squad": colors[g.id] } as CSSProperties}
            className="min-h-12 max-[410px]:gap-1.5 max-[410px]:px-2 max-[410px]:text-xs"
          >
            <span className="grid size-5 shrink-0 place-items-center rounded bg-(--squad) font-mono text-xs font-bold text-black">
              {g.id + 1}
            </span>
            <span>
              {g.count} {kinds[g.kind]}
            </span>
          </RadioGroupItem>
        ))}
      </RadioGroup>
    </div>
  )
}
