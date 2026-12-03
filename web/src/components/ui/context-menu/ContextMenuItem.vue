<script setup lang="ts">
import { ContextMenuItem } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  disabled?: boolean
  destructive?: boolean
  class?: HTMLAttributes['class']
}>()

const emit = defineEmits<{
  (e: 'select', event: Event): void
}>()
</script>

<template>
  <ContextMenuItem
    data-slot="context-menu-item"
    :disabled="disabled"
    :class="
      cn(
        'relative flex cursor-pointer items-center gap-2 rounded-md px-2.5 py-1.5 text-xs outline-none select-none transition-colors data-[disabled]:pointer-events-none data-[disabled]:opacity-50',
        destructive
          ? 'text-destructive data-[highlighted]:bg-destructive/10 data-[highlighted]:text-destructive'
          : 'data-[highlighted]:bg-accent data-[highlighted]:text-accent-foreground',
        props.class,
      )
    "
    @select="emit('select', $event)"
  >
    <slot />
  </ContextMenuItem>
</template>
