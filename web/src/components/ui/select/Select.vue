<script setup lang="ts">
import { SelectRoot } from 'reka-ui'

defineProps<{
  modelValue?: string
  defaultValue?: string
  disabled?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
}>()

function onUpdate(val: unknown) {
  if (typeof val === 'string') emit('update:modelValue', val)
}
</script>

<template>
  <SelectRoot
    :model-value="modelValue"
    :default-value="defaultValue"
    :disabled="disabled"
    @update:model-value="onUpdate"
  >
    <slot />
  </SelectRoot>
</template>
