import { t } from './i18n'

/**
 * 轻提示（toast）。
 *
 * 自己往 body 里挂节点，不依赖 UI 组件库：错误停 7 秒、普通提示 3.2 秒，
 * 多条同时出现时纵向堆叠；右侧的关闭按钮可以提前关掉，结束后自己移除。
 */
const ICONS = {
  success:
    '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>',
  error:
    '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/></svg>',
  close:
    '<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>',
}

const LEAVE_MS = 180

let container: HTMLDivElement | null = null

function getContainer(): HTMLDivElement {
  if (!container || !container.isConnected) {
    container = document.createElement('div')
    container.className = 'ui-toast-container'
    document.body.appendChild(container)
  }
  return container
}

export function showToast(text: string, error = false) {
  const item = document.createElement('div')
  item.className = `ui-toast ${error ? 'error' : 'success'}`
  item.setAttribute('role', 'status')

  const icon = document.createElement('span')
  icon.className = 'ui-toast-icon'
  icon.innerHTML = error ? ICONS.error : ICONS.success
  const content = document.createElement('span')
  content.className = 'ui-toast-content'
  content.textContent = text
  const close = document.createElement('button')
  close.type = 'button'
  close.className = 'ui-toast-close'
  close.title = t('titlebar.close')
  close.setAttribute('aria-label', t('titlebar.close'))
  close.innerHTML = ICONS.close
  item.append(icon, content, close)

  let dismissed = false
  let timer: number | undefined
  const dismiss = () => {
    if (dismissed) return
    dismissed = true
    window.clearTimeout(timer)
    item.classList.add('leaving')
    window.setTimeout(() => item.remove(), LEAVE_MS)
  }
  close.addEventListener('click', dismiss)
  timer = window.setTimeout(dismiss, error ? 7000 : 3200)

  getContainer().appendChild(item)
}
