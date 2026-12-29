import type { ComponentProps } from "react"
import { Button as ButtonPrimitive } from "@base-ui/react/button"
import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "@/lib/utils"

const buttonVariants = cva(
  "inline-flex shrink-0 items-center justify-center gap-2 rounded-lg text-sm font-medium whitespace-nowrap select-none transition-[background-color,border-color,color,scale] duration-150 active:scale-[.97] disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground shadow-xs hover:bg-[#ff895b]",
        outline:
          "border border-input bg-muted text-foreground shadow-xs hover:border-white/25 hover:bg-accent",
        ghost: "hover:bg-accent hover:text-foreground",
      },
      size: {
        default: "h-11 px-4",
        lg: "h-12 px-5",
        sm: "h-10 px-3 text-xs pointer-coarse:h-11",
        "icon-lg": "size-11",
      },
    },
    defaultVariants: { variant: "default", size: "default" },
  },
)
type Style = VariantProps<typeof buttonVariants>
export function Button({ className, variant, size, ...props }: ButtonPrimitive.Props & Style) {
  return (
    <ButtonPrimitive
      data-slot="button"
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    />
  )
}

// Keep links in the native tab order and expose their actual role to assistive technology.
export function ButtonLink({ className, variant, size, ...props }: ComponentProps<"a"> & Style) {
  return (
    <a data-slot="button" className={cn(buttonVariants({ variant, size }), className)} {...props} />
  )
}
