import { Select as SelectPrimitive } from "@base-ui/react/select"
import { Check, ChevronDown } from "lucide-react"
import { cn } from "@/lib/utils"

export const Select = SelectPrimitive.Root
export const SelectValue = SelectPrimitive.Value

export function SelectTrigger({ className, children, ...props }: SelectPrimitive.Trigger.Props) {
  return (
    <SelectPrimitive.Trigger
      data-slot="select-trigger"
      className={cn(
        "group/select border-input bg-muted hover:bg-accent data-popup-open:bg-accent flex h-11 w-full min-w-0 items-center gap-2 rounded-lg border px-3 text-left text-sm font-medium whitespace-nowrap shadow-xs transition-colors select-none hover:border-white/25 disabled:opacity-50 data-popup-open:border-white/30",
        className,
      )}
      {...props}
    >
      {children}
      <SelectPrimitive.Icon
        render={
          <ChevronDown className="text-muted-foreground ml-auto size-4 shrink-0 transition-transform duration-150 group-data-popup-open/select:rotate-180" />
        }
      />
    </SelectPrimitive.Trigger>
  )
}

export function SelectContent({ children, className, ...props }: SelectPrimitive.Popup.Props) {
  return (
    <SelectPrimitive.Portal>
      <SelectPrimitive.Positioner
        align="start"
        sideOffset={6}
        collisionPadding={10}
        alignItemWithTrigger={false}
        className="isolate z-50"
      >
        <SelectPrimitive.Popup
          data-slot="select-content"
          className={cn(
            "bg-popover text-foreground w-(--anchor-width) max-w-(--available-width) origin-(--transform-origin) rounded-xl border border-white/15 shadow-xl shadow-black/40 transition-[scale,opacity] duration-150 outline-none data-ending-style:opacity-0 data-starting-style:scale-[.97] data-starting-style:opacity-0",
            className,
          )}
          {...props}
        >
          <SelectPrimitive.List className="max-h-[min(23rem,var(--available-height))] overflow-y-auto overscroll-contain p-1.5">
            {children}
          </SelectPrimitive.List>
        </SelectPrimitive.Popup>
      </SelectPrimitive.Positioner>
    </SelectPrimitive.Portal>
  )
}

export function SelectItem({ className, children, ...props }: SelectPrimitive.Item.Props) {
  return (
    <SelectPrimitive.Item
      data-slot="select-item"
      className={cn(
        "data-highlighted:bg-accent relative flex min-h-11 cursor-pointer items-center rounded-lg py-2 pr-9 pl-2.5 text-sm font-medium outline-none select-none data-disabled:pointer-events-none data-disabled:opacity-50 data-selected:bg-white/5",
        className,
      )}
      {...props}
    >
      <SelectPrimitive.ItemText className="flex w-full items-center gap-3">
        {children}
      </SelectPrimitive.ItemText>
      <SelectPrimitive.ItemIndicator className="text-primary absolute right-3">
        <Check className="size-4" strokeWidth={2.6} />
      </SelectPrimitive.ItemIndicator>
    </SelectPrimitive.Item>
  )
}
