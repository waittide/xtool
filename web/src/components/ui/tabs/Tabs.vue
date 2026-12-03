<script setup lang="ts">
import { TabsRoot } from 'reka-ui'

defineProps<{
  modelValue?: string
  defaultValue?: string
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
}>()

function onUpdate(val: unknown) {
  if (typeof val === 'string') emit('update:modelValue', val)
}
</script>

<template>
  <TabsRoot
    data-slot="tabs"
    :model-value="modelValue"
    :default-value="defaultValue"
    @update:model-value="onUpdate"
  >
    <slot />
  </TabsRoot>
</template>
