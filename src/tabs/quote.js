(() => {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || !selection.rangeCount) return null;
  const range = selection.getRangeAt(0);
  const el = range.commonAncestorContainer;
  const root = el.nodeType === 1 ? el : el.parentElement;
  const skip = 'input,textarea,select,form,script,style,[contenteditable]:not([contenteditable=false]),[role=textbox],[hidden],[aria-hidden=true]';
  if (!root || root.closest(skip)) return null;
  // Не захватываем поля формы, даже если выделение заходит на них снаружи.
  for (const field of root.querySelectorAll(skip)) if (range.intersectsNode(field)) return null;
  return String(selection).trim().slice(0, 16386);
})()
