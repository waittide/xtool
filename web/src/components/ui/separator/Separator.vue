<script setup lang="ts">
import { Separator as RekaSeparator } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = withDefaults(
  defineProps<{
    orientation?: 'horizontal' | 'vertical'
    decorative?: boolean
    class?: HTMLAttributes['class']
  }>(),
  { orientation: 'horizontal', decorative: true },
)
</script>

<template>
  <RekaSeparator
    data-slot="separator"
    :orientation="orientation"
    :decorative="decorative"
    :class="
      cn(
        'bg-border shrink-0',
        orientation === 'horizontal' ? 'h-px w-full' : 'h-full w-px',
        props.class,
      )
    "
  />
</template>
