<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { Button } from '../button'
import Dialog from './Dialog.vue'

withDefaults(
  defineProps<{
    open: boolean
    title: string
    description?: string
    confirmText?: string
    cancelText?: string
    destructive?: boolean
    loading?: boolean
  }>(),
  {
    destructive: true,
    loading: false,
  },
)

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void
  (e: 'confirm'): void
  (e: 'cancel'): void
}>()

const { t } = useI18n()

function onCancel() {
  emit('update:open', false)
  emit('cancel')
}
</script>

<template>
  <Dialog
    :open="open"
    :title="title"
    :description="description"
    class="max-w-md"
    @update:open="emit('update:open', $event)"
  >
    <div class="flex justify-end gap-2 pt-2">
      <Button variant="outline" size="sm" :disabled="loading" @click="onCancel">
        {{ cancelText ?? t('common.cancel') }}
      </Button>
      <Button
        :variant="destructive ? 'destructive' : 'default'"
        size="sm"
        :loading="loading"
        @click="emit('confirm')"
      >
        {{ confirmText ?? t('common.confirm') }}
      </Button>
    </div>
  </Dialog>
</template>
