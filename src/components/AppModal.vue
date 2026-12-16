<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { X } from '../lib/icons'
import { t } from '../lib/i18n'

/**
 * 轻量弹窗外壳，替代 Arco Modal。
 *
 * 只覆盖应用真正用到的能力：标题栏、遮罩关闭、ESC 关闭、
 * 「确定前钩子」（返回 false 保持打开）以及退场动画播完后再发 close。
 * 和原来一样，调用方要等 close 才卸载组件，否则退场动画会被掐掉。
 */
const props = withDefaults(
  defineProps<{
    visible: boolean
    title: string
    width?: number | string
    modalClass?: string
    maskClosable?: boolean
    okText?: string
    cancelText?: string
    okDisabled?: boolean
    okDanger?: boolean
    /** 返回 false 时保持弹窗打开（保存失败原地重试） */
    onBeforeOk?: () => boolean | Promise<boolean>
  }>(),
  { width: 520, maskClosable: true },
)

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  ok: []
  close: []
}>()

const open = ref(props.visible)
const okPending = ref(false)
let closed = false

watch(
  () => props.visible,
  (visible) => {
    if (visible) {
      open.value = true
      closed = false
    } else {
      open.value = false
    }
  },
)

function requestClose() {
  if (!open.value) return
  open.value = false
  emit('update:visible', false)
}

// 直接更新透明度，避免 WebKitGTK 在 CSS 动画收尾时短暂恢复原样。
let animationFrame = 0
let finishFade: (() => void) | undefined

function cancelFade() {
  cancelAnimationFrame(animationFrame)
  finishFade = undefined
}

function onVisibilityChange() {
  if (document.hidden) finishFade?.()
}

function fade(element: Element, target: 0 | 1, done: () => void) {
  cancelFade()
  const root = element as HTMLElement
  if (window.matchMedia('(prefers-reduced-motion: reduce)').matches || document.hidden) {
    root.style.opacity = String(target)
    done()
    return
  }

  const from = Number(root.style.opacity || 1)
  const started = performance.now()

  function finish() {
    cancelFade()
    root.style.opacity = String(target)
    done()
  }

  finishFade = finish
  function step(now: number) {
    const progress = Math.min(1, Math.max(0, (now - started) / 180))
    const eased = progress * progress * (3 - 2 * progress)
    root.style.opacity = String(from + (target - from) * eased)
    if (progress < 1) {
      animationFrame = requestAnimationFrame(step)
    } else {
      // 先绘制最后一帧，再交给 Vue 移除节点。
      animationFrame = requestAnimationFrame(finish)
    }
  }
  animationFrame = requestAnimationFrame(step)
}

function beforeEnter(element: Element) {
  const root = element as HTMLElement
  root.style.opacity = '0'
}

function enter(element: Element, done: () => void) {
  fade(element, 1, done)
}

function leave(element: Element, done: () => void) {
  fade(element, 0, done)
}

function afterLeave() {
  if (closed) return
  closed = true
  emit('close')
}

async function handleOk() {
  if (okPending.value || props.okDisabled) return
  if (props.onBeforeOk) {
    okPending.value = true
    let passed = false
    try {
      passed = await props.onBeforeOk()
    } finally {
      okPending.value = false
    }
    if (!passed) return
  }
  emit('ok')
  requestClose()
}

function onMaskClick() {
  if (props.maskClosable) requestClose()
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && open.value) requestClose()
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  document.addEventListener('visibilitychange', onVisibilityChange)
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  document.removeEventListener('visibilitychange', onVisibilityChange)
  cancelFade()
})
</script>

<template>
  <Teleport to="body">
    <Transition
      appear
      :css="false"
      @before-enter="beforeEnter"
      @enter="enter"
      @enter-cancelled="cancelFade"
      @leave="leave"
      @after-leave="afterLeave"
    >
      <div v-if="open" class="ui-modal-root">
        <div class="ui-modal-mask" @click="onMaskClick" />
        <div class="ui-modal-wrap">
          <div
            class="ui-modal"
            :class="modalClass"
            :style="{ width: typeof width === 'number' ? `${width}px` : width }"
            role="dialog"
            aria-modal="true"
            :aria-label="title"
          >
            <div class="ui-modal-header">
              <div class="ui-modal-title">{{ title }}</div>
              <button
                type="button"
                class="ui-modal-close"
                :aria-label="t('titlebar.close')"
                :title="t('titlebar.close')"
                @click="requestClose"
              >
                <X :size="14" />
              </button>
            </div>
            <div class="ui-modal-body"><slot /></div>
            <div class="ui-modal-footer">
              <button type="button" class="ui-modal-btn" @click="requestClose">
                {{ cancelText }}
              </button>
              <button
                type="button"
                class="ui-modal-btn primary"
                :class="{ danger: okDanger }"
                :disabled="okDisabled || okPending"
                @click="handleOk"
              >
                {{ okText }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
