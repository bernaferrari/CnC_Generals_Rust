import { Button } from "@/components/ui/button"
import { ChevronsLeft } from "lucide-react"
import { useState, type CSSProperties } from "react"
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
  reverse,
  waiting,
  finished,
}: {
  groups: World["groups"]
  selected: number
  choose: (id: number) => void
  reverse: (id: number, enabled: boolean) => void
  waiting: ReadonlySet<number> | undefined
  finished: boolean
}) {
  const [backing, setBacking] = useState<number[]>([])
  const current = groups.find((g) => g.id === selected)
  const active = backing.includes(selected)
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
            aria-label={`Squad ${g.id + 1}, ${g.count} ${kinds[g.kind]}, ${g.length} by ${g.width}, top speed ${g.speed} units per second${backing.includes(g.id) ? ", reverse gear" : ""}${waiting?.has(g.id) ? ", waiting for orders" : ""}`}
            style={{ "--squad": colors[g.id] } as CSSProperties}
            className="min-h-11 py-2 max-sm:gap-1.5 max-sm:px-2 max-sm:text-xs lg:min-h-14"
          >
            <span className="grid size-5 shrink-0 place-items-center rounded bg-(--squad) font-mono text-xs font-bold text-black">
              {g.id + 1}
            </span>
            <span className="grid gap-0.5 text-left">
              <span>
                {g.count} {kinds[g.kind]}
                {waiting?.has(g.id) && <span className="block lg:hidden">Awaiting orders</span>}
                {backing.includes(g.id) && <span className="text-primary"> · R</span>}
              </span>
              <span className="text-muted-foreground font-mono text-[11px] max-lg:hidden">
                {waiting?.has(g.id) ? "Awaiting orders" : `${g.length}×${g.width} · ${g.speed} u/s`}
              </span>
            </span>
          </RadioGroupItem>
        ))}
      </RadioGroup>
      {current && current.kind !== "car" && current.kind !== "infantry" && (
        <Button
          className="aria-pressed:border-primary aria-pressed:text-primary mt-2 w-full"
          variant="outline"
          size="sm"
          aria-pressed={active}
          disabled={finished}
          onClick={() => {
            reverse(selected, !active)
            setBacking(active ? backing.filter((id) => id !== selected) : [...backing, selected])
          }}
        >
          <ChevronsLeft /> Reverse squad {selected + 1}
        </Button>
      )}
    </div>
  )
}
