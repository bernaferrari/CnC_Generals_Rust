import { Tabs as TabsPrimitive } from "@base-ui/react/tabs"
import { cn } from "@/lib/utils"

export function Tabs({ className, ...props }: TabsPrimitive.Root.Props) {
  return (
    <TabsPrimitive.Root
      data-slot="tabs"
      className={cn("flex flex-col gap-2", className)}
      {...props}
    />
  )
}
export function TabsList({
  className,
  variant = "default",
  ...props
}: TabsPrimitive.List.Props & { variant?: "line" | "default" }) {
  return (
    <TabsPrimitive.List
      data-slot="tabs-list"
      data-variant={variant}
      activateOnFocus
      className={cn(
        "group/tabs-list bg-muted text-muted-foreground inline-flex w-fit items-center gap-1 rounded-xl border p-1",
        variant === "line" && "rounded-none border-x-0 border-t-0 bg-transparent p-0",
        className,
      )}
      {...props}
    />
  )
}
export function TabsTrigger({ className, ...props }: TabsPrimitive.Tab.Props) {
  return (
    <TabsPrimitive.Tab
      data-slot="tabs-trigger"
      className={cn(
        "data-active:bg-accent relative inline-flex h-10 min-w-0 items-center justify-center rounded-lg border border-transparent px-3 text-sm font-medium whitespace-nowrap transition-colors hover:bg-white/5 hover:text-white focus-visible:z-10 data-active:border-white/10 data-active:text-white data-active:shadow-sm pointer-coarse:h-11",
        "group-data-[variant=line]/tabs-list:data-active:after:bg-primary group-data-[variant=line]/tabs-list:rounded-none group-data-[variant=line]/tabs-list:border-transparent group-data-[variant=line]/tabs-list:bg-transparent group-data-[variant=line]/tabs-list:shadow-none group-data-[variant=line]/tabs-list:after:absolute group-data-[variant=line]/tabs-list:after:inset-x-0 group-data-[variant=line]/tabs-list:after:-bottom-0.5 group-data-[variant=line]/tabs-list:after:h-0.5",
        className,
      )}
      {...props}
    />
  )
}
export function TabsContent({ className, ...props }: TabsPrimitive.Panel.Props) {
  return (
    <TabsPrimitive.Panel
      data-slot="tabs-content"
      className={cn("min-w-0 flex-1", className)}
      {...props}
    />
  )
}
