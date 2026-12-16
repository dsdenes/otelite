// Shared overlay modal scaffolding for trace/session detail dialogs.

function openModal({ id, headerHtml, bodyHtml }) {
    const existing = document.getElementById(id);
    if (existing) existing.remove();

    const modal = document.createElement('div');
    modal.id = id;
    modal.style.cssText = `
        position: fixed; inset: 0; z-index: 9999;
        background: rgba(0,0,0,0.85);
        display: flex; align-items: center; justify-content: center;
        padding: 2rem;
    `;

    const box = document.createElement('div');
    box.style.cssText = `
        background: var(--bg-secondary);
        border: 1px solid var(--accent-color);
        border-radius: 8px;
        width: 100%; max-width: 1100px;
        max-height: 90vh;
        display: flex; flex-direction: column;
        overflow: hidden;
    `;
    box.innerHTML = headerHtml + bodyHtml;
    modal.appendChild(box);
    document.body.appendChild(modal);

    // The header is rendered first, so its first button is the close control.
    const closeButton = box.querySelector('button');
    if (closeButton) closeButton.addEventListener('click', () => modal.remove());
    modal.addEventListener('click', e => { if (e.target === modal) modal.remove(); });
    return modal;
}

export { openModal };
