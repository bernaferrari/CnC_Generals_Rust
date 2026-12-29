// Adapted from shadcn/ui · base-nova (Base UI). See web/NOTICE.txt.
import { Slider as SliderPrimitive } from "@base-ui/react/slider"
import { cn } from "@/lib/utils"

function Slider({
  className,
  label,
  format,
  value,
  min = 0,
  max = 100,
  ...props
}: SliderPrimitive.Root.Props<number> & { label: string; format: (value: number) => string }) {
  return (
    <SliderPrimitive.Root
      className={cn(
        "data-[orientation=horizontal]:w-full data-[orientation=vertical]:h-full",
        className,
      )}
      data-slot="slider"
      value={value}
      min={min}
      max={max}
      thumbAlignment="edge"
      {...props}
    >
      <SliderPrimitive.Control className="group/slider relative flex h-11 w-full cursor-pointer touch-none items-center select-none data-disabled:opacity-50 data-[orientation=vertical]:h-full data-[orientation=vertical]:min-h-40 data-[orientation=vertical]:w-auto data-[orientation=vertical]:flex-col">
        <SliderPrimitive.Track
          data-slot="slider-track"
          className="relative grow overflow-hidden rounded-full bg-white/15 select-none data-[orientation=horizontal]:h-1.5 data-[orientation=horizontal]:w-full data-[orientation=vertical]:h-full data-[orientation=vertical]:w-1"
        >
          <SliderPrimitive.Indicator
            data-slot="slider-range"
            className="bg-primary select-none data-[orientation=horizontal]:h-full data-[orientation=vertical]:w-full"
          />
        </SliderPrimitive.Track>

        <SliderPrimitive.Thumb
          data-slot="slider-thumb"
          aria-label={label}
          getAriaValueText={(_, value) => format(value)}
          className="border-primary ring-primary/25 relative block size-3.5 shrink-0 rounded-full border-2 bg-white shadow-md transition-[scale,box-shadow] duration-150 select-none group-hover/slider:scale-110 group-hover/slider:ring-4 after:absolute after:-inset-3 focus-within:ring-4 focus-within:outline-2 focus-within:outline-white active:scale-110 disabled:pointer-events-none disabled:opacity-50"
        />
      </SliderPrimitive.Control>
    </SliderPrimitive.Root>
  )
}

export { Slider }
