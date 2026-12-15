// Insert `element` into `container` so that children stay sorted by action id. Rows from the
// initial subscription are not guaranteed to arrive in id order; live inserts usually append.
export function insertById(container: HTMLElement, element: HTMLElement, id: bigint) {
    element.dataset.actionId = id.toString();
    let before: Element | null = null;
    for (let child = container.lastElementChild; child; child = child.previousElementSibling) {
        const childId = (child as HTMLElement).dataset.actionId;
        if (childId === undefined || BigInt(childId) < id) break;
        before = child;
    }
    container.insertBefore(element, before);
}
