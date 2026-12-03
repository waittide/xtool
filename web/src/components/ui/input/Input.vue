<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { ref } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
  defaultValue?: string | number
  modelValue?: string | number | null
}>()

const emits = defineEmits<{
  (e: 'update:modelValue', payload: string): void
}>()

const inputEl = ref<HTMLInputElement | null>(null)

function onInput(event: Event): void {
  emits('update:modelValue', (event.target as HTMLInputElement).value)
}

defineExpose({
  el: inputEl,
  focus: () => inputEl.value?.focus(),
})
</script>

<template>
  <input
    ref="inputEl"
    data-slot="input"
    :value="modelValue ?? defaultValue ?? ''"
    :class="
      cn(
        'placeholder:text-muted-foreground selection:bg-primary selection:text-primary-foreground dark:bg-input/30 border-input flex h-9 w-full min-w-0 rounded-md border bg-background px-3 py-1 text-sm shadow-xs transition-[color,box-shadow] outline-none disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50',
        'focus-visible:border-ring focus-visible:ring-ring/50 focus-visible:ring-[3px]',
        props.class,
      )
    "
    @input="onInput"
  />
</template>
