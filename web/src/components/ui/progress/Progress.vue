<script setup lang="ts">
import { ProgressIndicator, ProgressRoot } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = withDefaults(
  defineProps<{
    modelValue?: number
    class?: HTMLAttributes['class']
    indicatorClass?: HTMLAttributes['class']
  }>(),
  { modelValue: 0 },
)
</script>

<template>
  <ProgressRoot
    data-slot="progress"
    :model-value="modelValue"
    :class="cn('bg-primary/15 relative h-1.5 w-full overflow-hidden rounded-full', props.class)"
  >
    <ProgressIndicator
      data-slot="progress-indicator"
      :class="cn('bg-primary h-full w-full flex-1 transition-all', props.indicatorClass)"
      :style="{ transform: `translateX(-${100 - Math.min(100, Math.max(0, modelValue ?? 0))}%)` }"
    />
  </ProgressRoot>
</template>
