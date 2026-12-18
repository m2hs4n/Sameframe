/**
 * Sameframe design system (docs/DESIGN.md §3). Import from `#lib/ui`:
 * `import { Button, Modal, toast } from '#lib/ui';`
 * Pages must not restyle primitives ad hoc — extend these instead.
 */
export { default as Avatar } from './Avatar.svelte';
export { default as AvatarStack } from './AvatarStack.svelte';
export { default as Badge } from './Badge.svelte';
export { default as Button } from './Button.svelte';
export { default as Card } from './Card.svelte';
export { default as Checkbox } from './Checkbox.svelte';
export { default as ConfirmDialog } from './ConfirmDialog.svelte';
export { default as CopyField } from './CopyField.svelte';
export { default as EmptyState } from './EmptyState.svelte';
export { default as ErrorState } from './ErrorState.svelte';
export { default as Field } from './Field.svelte';
export { default as Input } from './Input.svelte';
export { default as Menu } from './Menu.svelte';
export { default as Modal } from './Modal.svelte';
export { default as Popover } from './Popover.svelte';
export { default as Progress } from './Progress.svelte';
export { default as Segmented } from './Segmented.svelte';
export { default as Select } from './Select.svelte';
export { default as Skeleton } from './Skeleton.svelte';
export { default as Slider } from './Slider.svelte';
export { default as Spinner } from './Spinner.svelte';
export { default as Switch } from './Switch.svelte';
export { default as TabPanel } from './TabPanel.svelte';
export { default as Tabs } from './Tabs.svelte';
export { default as Textarea } from './Textarea.svelte';
export { default as Time } from './Time.svelte';
export { default as Toaster } from './Toaster.svelte';
export { default as Tooltip } from './Tooltip.svelte';

export { toast, type ToastOptions, type ToastTone } from './toast.svelte';
export { clock } from './clock.svelte';
export { layer, portalTarget } from './layer.svelte';
export type { ButtonSize, ButtonVariant } from './Button.svelte';
export type { BadgeTone } from './Badge.svelte';
export type { AvatarSize } from './Avatar.svelte';
export type { FieldControlProps } from './Field.svelte';
export type { MenuAction, MenuEntry, MenuTriggerProps } from './Menu.svelte';
export type { PopoverTriggerProps } from './Popover.svelte';
export type { SegmentedOption } from './Segmented.svelte';
export type { SelectOption } from './Select.svelte';
export type { TabItem } from './Tabs.svelte';
export type { TooltipTriggerProps } from './Tooltip.svelte';
