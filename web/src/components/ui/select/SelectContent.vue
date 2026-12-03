<script setup lang="ts">
import { SelectContent, SelectPortal, SelectViewport } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = withDefaults(
  defineProps<{
    position?: 'popper' | 'item-aligned'
    class?: HTMLAttributes['class']
  }>(),
  { position: 'popper' },
)
</script>

<template>
  <SelectPortal>
    <SelectContent
      data-slot="select-content"
      :position="position"
      :side-offset="4"
      :class="
        cn(
          'bg-popover text-popover-foreground data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95 relative z-50 max-h-72 min-w-[8rem] overflow-hidden rounded-md border border-border shadow-md',
          position === 'popper' && 'w-[var(--reka-select-trigger-width)]',
          props.class,
        )
      "
    >
      <SelectViewport class="p-1">
        <slot />
      </SelectViewport>
    </SelectContent>
  </SelectPortal>
</template>
