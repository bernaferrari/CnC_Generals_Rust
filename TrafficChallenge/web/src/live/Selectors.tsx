import {
  Select,
  SelectContent,
  SelectItem,
  SelectGroup,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { planners } from "@/planners"
import type { Planner } from "@/model"
import { cn } from "@/lib/utils"

import { courses } from "./courses"

export const order = ["starter", "hybrid", "flow", "direct"] as const satisfies readonly Planner[]
export const policies = order.map((id) => planners[id])

function MapIcon({ course, small = false }: { course: number; small?: boolean }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 40 26"
      className={cn(
        "shrink-0 rounded bg-[#27333d] ring-1 ring-white/10",
        small ? "w-7 max-[385px]:hidden" : "w-11",
      )}
    >
      <path d={courses[course].path} fill="#8796a4" />
      <path fill="#ff915d" d="M4 10h3v2H4zM4 14h3v2H4zM8 10h3v2H8zM8 14h3v2H8z" />
      <path fill="#71bbfd" d="M29 10h3v2h-3zM29 14h3v2h-3zM33 10h3v2h-3zM33 14h3v2h-3z" />
    </svg>
  )
}

type Choice = { value: number; onChange: (value: number) => void }
export function CourseSelect({ value, onChange }: Choice) {
  return (
    <div className="grid min-w-0 gap-1.5">
      <span className="label" id="course-label">
        Course
      </span>
      <Select
        value={value}
        onValueChange={(v) => {
          if (v !== null) onChange(v)
        }}
      >
        <SelectTrigger aria-labelledby="course-label" className="max-sm:px-2.5 max-sm:text-[13px]">
          <MapIcon course={value} small />
          <SelectValue>{courses[value].name}</SelectValue>
        </SelectTrigger>
        <SelectContent className="w-66">
          <SelectGroup>
            <SelectLabel>Course</SelectLabel>
            {courses.map(({ name, count }, i) => (
              <SelectItem label={name} key={name} value={i}>
                <MapIcon course={i} />
                <span className="grid gap-0.5">
                  {name}
                  <span className="text-muted-foreground font-mono text-[11px]">{count} units</span>
                </span>
              </SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
    </div>
  )
}

export function PlannerSelect({ value, onChange, label = "Planner" }: Choice & { label?: string }) {
  const { title, icon: Icon, color } = policies[value]
  return (
    <div className="grid min-w-0 gap-1.5">
      <span className="label" id={label}>
        {label}
      </span>
      <Select
        value={value}
        onValueChange={(v) => {
          if (v !== null) onChange(v)
        }}
      >
        <SelectTrigger aria-labelledby={label} className="max-sm:px-2.5 max-sm:text-[13px]">
          <Icon className="size-4 shrink-0" style={{ color }} />
          <SelectValue>{title}</SelectValue>
        </SelectTrigger>
        <SelectContent className="w-80">
          <SelectGroup>
            <SelectLabel>Strategy</SelectLabel>
            {policies.map(({ title, icon: Graphic, color, strategy }, i) => (
              <SelectItem label={title} key={title} value={i}>
                <span
                  className="grid size-8 shrink-0 place-items-center rounded-lg"
                  style={{ backgroundColor: color + "18", color }}
                >
                  <Graphic className="size-4" />
                </span>
                <span className="grid gap-1">
                  {title}
                  <span className="text-muted-foreground text-xs leading-relaxed font-normal">
                    {strategy}
                  </span>
                </span>
              </SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
    </div>
  )
}
export function SpeedSelect({ value, onChange, disabled }: Choice & { disabled: boolean }) {
  return (
    <Select
      value={value}
      disabled={disabled}
      onValueChange={(v) => {
        if (v !== null) onChange(v)
      }}
    >
      <SelectTrigger
        aria-label="Simulation speed"
        className="w-21 shrink-0 gap-1 px-2.5 font-mono text-sm max-sm:ml-auto"
      >
        <SelectValue>{value}×</SelectValue>
      </SelectTrigger>
      <SelectContent className="w-32">
        <SelectGroup>
          <SelectLabel>Speed</SelectLabel>
          {[0.5, 1, 2, 4].map((speed) => (
            <SelectItem className="font-mono text-xs" key={speed} value={speed} label={speed + "×"}>
              {speed}×
            </SelectItem>
          ))}
        </SelectGroup>
      </SelectContent>
    </Select>
  )
}
