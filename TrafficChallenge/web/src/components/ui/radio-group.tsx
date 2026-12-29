import { RadioGroup as Group } from "@base-ui/react/radio-group"
import { Radio } from "@base-ui/react/radio"
import { cn } from "@/lib/utils"

export const RadioGroup = Group
export function RadioGroupItem({ className, children, ...props }: Radio.Root.Props) {
  return (
    <Radio.Root
      data-slot="radio-group-item"
      className={cn(
        "bg-background hover:bg-accent flex min-h-11 min-w-0 cursor-pointer items-center gap-2.5 rounded-lg border px-3 text-sm font-medium transition-colors select-none data-checked:border-(--squad) data-checked:bg-[color-mix(in_srgb,var(--squad)_9%,var(--color-background))]",
        className,
      )}
      {...props}
    >
      {children}
      <span className="ml-auto grid size-4 shrink-0 place-items-center rounded-full border border-white/25">
        <Radio.Indicator className="size-2 rounded-full bg-(--squad)" />
      </span>
    </Radio.Root>
  )
}
