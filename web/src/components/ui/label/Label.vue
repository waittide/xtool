<script setup lang="ts">
import { Label as RekaLabel } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  for?: string
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <RekaLabel
    data-slot="label"
    :for="props.for"
    :class="cn('text-xs font-medium leading-none text-foreground select-none', props.class)"
  >
    <slot />
  </RekaLabel>
</template>
