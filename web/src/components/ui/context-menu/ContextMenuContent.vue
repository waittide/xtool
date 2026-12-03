<script setup lang="ts">
import { ContextMenuContent, ContextMenuPortal } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
  to?: string | HTMLElement | null
}>()
</script>

<template>
  <ContextMenuPortal :to="props.to ?? undefined">
    <ContextMenuContent
      data-slot="context-menu-content"
      :class="
        cn(
          'bg-popover text-popover-foreground data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95 z-50 min-w-44 overflow-hidden rounded-lg border border-border p-1 shadow-lg',
          props.class,
        )
      "
    >
      <slot />
    </ContextMenuContent>
  </ContextMenuPortal>
</template>
