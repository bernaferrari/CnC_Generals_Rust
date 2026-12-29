import { Popover } from "@base-ui/react/popover"
import { CircleHelp } from "lucide-react"

// Click, tap or use Enter. Unlike a hover tooltip this works on touch screens.
export function Help({ name, help }: { name: string; help: string }) {
  return (
    <Popover.Root>
      <Popover.Trigger
        aria-label={name + " explained"}
        className="inline-flex min-h-11 min-w-11 items-center justify-end gap-1 tracking-[.08em] uppercase hover:text-white aria-expanded:text-white"
      >
        {name}
        <CircleHelp className="size-3.5" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner sideOffset={6} collisionPadding={12} className="z-50">
          <Popover.Popup className="bg-popover text-foreground max-w-[min(18rem,var(--available-width))] origin-(--transform-origin) rounded-xl border border-white/15 p-4 text-sm shadow-xl shadow-black/40 transition-[scale,opacity] duration-150 outline-none data-ending-style:opacity-0 data-starting-style:scale-[.97] data-starting-style:opacity-0">
            <Popover.Title className="font-semibold">{name}</Popover.Title>
            <Popover.Description className="mt-1 leading-relaxed text-[#c7cdd6]">
              {help}
            </Popover.Description>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  )
}
