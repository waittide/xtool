<script setup lang="ts">
import { ContextMenuTrigger } from 'reka-ui'

defineProps<{
  asChild?: boolean
  disabled?: boolean
}>()
</script>

<template>
  <ContextMenuTrigger :as-child="asChild" :disabled="disabled">
    <slot />
  </ContextMenuTrigger>
</template>
