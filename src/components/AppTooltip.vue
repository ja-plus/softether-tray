<script setup lang="ts">
import { nextTick, ref } from 'vue'

/**
 * 轻量悬浮提示，替代 Arco Tooltip。
 *
 * 触发区 hover / 键盘 focus 时显示，内容挂到 body 上并按触发区位置做
 * 视口内夹取，避免长路径或贴边按钮把气泡挤出窗口。
 */
const props = withDefaults(defineProps<{ content?: string; position?: 'top' | 'bottom' }>(), {
  position: 'bottom',
})

const open = ref(false)
const host = ref<HTMLElement | null>(null)
const tip = ref<HTMLElement | null>(null)
const tipStyle = ref<Record<string, string>>({})

function place() {
  const rect = host.value?.getBoundingClientRect()
  const box = tip.value?.getBoundingClientRect()
  if (!rect || !box) return
  const gap = 6
  const margin = 8
  let left = rect.left + rect.width / 2 - box.width / 2
  left = Math.max(margin, Math.min(left, window.innerWidth - box.width - margin))
  let top = props.position === 'top' ? rect.top - box.height - gap : rect.bottom + gap
  if (props.position !== 'top' && top + box.height > window.innerHeight - margin) {
    top = rect.top - box.height - gap
  } else if (props.position === 'top' && top < margin) {
    top = rect.bottom + gap
  }
  tipStyle.value = { left: `${left}px`, top: `${top}px` }
}

function show() {
  open.value = true
  void nextTick(place)
}

function hide() {
  open.value = false
}
</script>

<template>
  <span
    ref="host"
    class="ui-tooltip-host"
    @mouseenter="show"
    @mouseleave="hide"
    @focusin="show"
    @focusout="hide"
  >
    <slot />
    <Teleport to="body">
      <div v-if="open" ref="tip" class="ui-tooltip" role="tooltip" :style="tipStyle">
        <slot name="content">{{ content }}</slot>
      </div>
    </Teleport>
  </span>
</template>
