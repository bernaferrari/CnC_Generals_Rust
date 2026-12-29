import { Button } from "@/components/ui/button"
import { ChevronsLeft } from "lucide-react"
import { useState, type CSSProperties } from "react"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { colors } from "./units"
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
  arrivals,
  finished,
}: {
  groups: World["groups"]
  selected: number
  choose: (id: number) => void
  reverse: (id: number, enabled: boolean) => void
  arrivals: ReadonlyMap<number, number> | undefined
  waiting: ReadonlySet<number> | undefined
  finished: boolean
}) {
  const [backing, setBacking] = useState<number[]>([])
  const current = groups.find((g) => g.id === selected)
  const active = backing.includes(selected)
  if (!groups.length)
    return (
      <div aria-hidden className="grid grid-cols-2 gap-2 pt-6 lg:grid-cols-1">
        {[1, 2, 3].map((i) => (
          <div key={i} className="bg-muted h-[52px] rounded-lg border lg:h-14" />
        ))}
        <div className="col-span-full h-11 rounded-lg border" />
      </div>
    )
  return (
    <div>
      <div id="squad-label" className="label mb-2">
        Squads <span className="float-right hidden pr-10 lg:inline">Settled</span>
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
            aria-label={`Squad ${g.id + 1}, ${g.count} ${kinds[g.kind]}, ${g.length} by ${g.width}, top speed ${g.speed} units per second, ${arrivals?.get(g.id) ?? 0} settled${backing.includes(g.id) ? ", reverse gear" : ""}${waiting?.has(g.id) ? ", waiting for orders" : ""}`}
            style={{ "--squad": colors[g.id] } as CSSProperties}
            className="relative min-h-[52px] overflow-hidden py-1.5 max-sm:gap-1.5 max-sm:px-2 max-sm:text-xs lg:min-h-14 max-lg:[&>span:last-child]:hidden lg:[&>span:last-child]:ml-0"
          >
            <span className="grid size-5 shrink-0 place-items-center rounded bg-(--squad) font-mono text-xs font-bold text-black">
              {g.id + 1}
            </span>
            <span className="grid min-w-0 gap-0.5 text-left">
              <span className="whitespace-nowrap first-letter:uppercase">{kinds[g.kind]}</span>
              <span className="text-muted-foreground text-[11px]">
                {waiting?.has(g.id) ? (
                  "Waiting"
                ) : (
                  <>
                    <span className="lg:hidden">
                      {arrivals?.get(g.id) ?? 0}/{g.count} settled
                    </span>
                    <span className="font-mono max-lg:hidden">
                      {g.length}×{g.width} · {g.speed} u/s
                    </span>
                  </>
                )}
                {backing.includes(g.id) && <span className="text-primary"> · R</span>}
              </span>
            </span>
            <span className="ml-auto hidden font-mono text-xs text-(--squad) lg:inline" aria-hidden>
              {arrivals?.get(g.id) ?? 0}/{g.count}
            </span>
            <span
              className="pointer-events-none absolute inset-x-0 bottom-0 h-[2px] origin-left bg-(--squad) motion-safe:transition-transform motion-safe:duration-200"
              style={{ transform: "scaleX(" + (arrivals?.get(g.id) ?? 0) / g.count + ")" }}
            />
          </RadioGroupItem>
        ))}
      </RadioGroup>
      {current && current.kind !== "car" && current.kind !== "infantry" && (
        <Button
          className="aria-pressed:border-primary aria-pressed:text-primary mt-2 w-full text-[13px]"
          variant="outline"
          size="default"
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
