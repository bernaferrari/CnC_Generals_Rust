import { useRef } from "react"
import { cn } from "@/lib/utils"

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
}

type Props = {
  name: string
  paired: boolean
  expanded: boolean
  zoom: number
  setZoom: (z: number) => void
  hover: (x: number, y: number) => void
  leave: () => void
  order: (x: number, y: number) => void
  pan: (dx: number, dy: number) => void
  move: (dx: number, dy: number) => void
  confirm: () => void
  toggle: () => void
  square: boolean
}
export function MapCanvas({
  name,
  paired,
  expanded,
  zoom,
  setZoom,
  hover,
  leave,
  order,
  pan,
  move,
  confirm,
  toggle,
  square,
}: Props) {
  const drag = useRef<{ id: number; x: number; y: number; moved: boolean } | null>(null)
  return (
    <canvas
      tabIndex={0}
      aria-label={name + " live traffic map"}
      aria-describedby="order-help"
      className={cn(
        "block w-full focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-white",
        square ? "aspect-square lg:aspect-[16/10]" : "aspect-[16/10]",
        paired
          ? "max-h-[clamp(145px,calc(50svh-254px),240px)] md:max-h-[clamp(220px,calc(100svh-435px),600px)]"
          : "max-h-[560px] lg:max-h-[clamp(340px,calc(100svh-350px),560px)]",
        expanded &&
          (paired
            ? "h-[clamp(150px,calc(50dvh-218px),400px)] max-h-none md:h-[max(220px,calc(100dvh-365px))] md:max-h-none"
            : "h-[48dvh] max-h-none lg:h-[max(200px,calc(100dvh-252px))] lg:max-h-none"),
        zoom > 1 ? "cursor-grab touch-none active:cursor-grabbing" : !paired && "cursor-crosshair",
      )}
      onPointerDown={(e) => {
        if (!e.isPrimary || e.button !== 0) return
        e.currentTarget.setPointerCapture(e.pointerId)
        if (!paired && e.pointerType === "touch") hover(e.clientX, e.clientY)
        drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false }
      }}
      onPointerCancel={leave}
      onPointerLeave={leave}
      onPointerMove={(e) => {
        if (!paired && e.pointerType === "mouse" && e.buttons === 0) {
          hover(e.clientX, e.clientY)
          return
        }
        const d = drag.current
        if (!d || d.id !== e.pointerId) return
        const dx = e.clientX - d.x,
          dy = e.clientY - d.y
        if (!d.moved && Math.hypot(dx, dy) < 5) return
        d.moved = true
        if (zoom > 1) pan(dx, dy)
        else leave()
        d.x = e.clientX
        d.y = e.clientY
      }}
      onPointerUp={(e) => {
        const d = drag.current
        if (!d || d.id !== e.pointerId) return
        if (!paired && !d.moved) order(e.clientX, e.clientY)
        drag.current = null
      }}
      onLostPointerCapture={() => {
        drag.current = null
      }}
      onKeyDown={(e) => {
        if (e.metaKey || e.ctrlKey || e.altKey) return
        if (e.key === "Enter" && !paired) confirm()
        else if (e.key === " ") toggle()
        else if (e.key === "+" || e.key === "=") setZoom(zoom * 2)
        else if (e.key === "-") setZoom(zoom / 2)
        else if (e.key === "0") setZoom(1)
        else if (Object.hasOwn(arrows, e.key)) {
          const [x, y] = arrows[e.key]
          if (paired || e.shiftKey) pan(-x * 48, -y * 48)
          else move(x, y)
        } else return
        e.preventDefault()
      }}
    />
  )
}
