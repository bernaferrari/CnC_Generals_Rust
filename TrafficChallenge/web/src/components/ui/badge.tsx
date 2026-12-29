import type { ComponentProps } from "react"
import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "@/lib/utils"

const badgeVariants = cva(
  "inline-flex shrink-0 items-center gap-1.5 rounded-md border px-2 py-1 text-xs font-medium whitespace-nowrap [&_svg]:size-3.5",
  {
    variants: {
      variant: {
        default: "border-input bg-muted text-muted-foreground",
        success: "border-emerald-400/15 bg-emerald-400/[.07] text-emerald-300",
        warning: "border-orange-400/15 bg-orange-400/[.08] text-orange-300",
      },
    },
    defaultVariants: { variant: "default" },
  },
)
export function Badge({
  className,
  variant,
  ...props
}: ComponentProps<"span"> & VariantProps<typeof badgeVariants>) {
  return <span data-slot="badge" className={cn(badgeVariants({ variant }), className)} {...props} />
}
