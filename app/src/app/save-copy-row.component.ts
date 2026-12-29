import { CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  Injector,
  computed,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import type { SaveCopy, SaveSlot } from './backend.types';
import { formatTimeSince } from './display-format';
import { rescueFocusOnChange } from './focus-rescue';
import { IconComponent } from './icon.component';
import {
  describeCopy,
  describeOtherDifficulty,
  describeProgress,
  describeReason,
  formatMoment,
  formatTime,
} from './save-copies';

/** One save in the list. The page asks the questions and does the work. */
@Component({
  selector: 'app-save-copy-row',
  imports: [CdkMenu, CdkMenuItem, CdkMenuTrigger, IconComponent],
  templateUrl: './save-copy-row.component.html',
  host: { class: 'block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SaveCopyRowComponent {
  readonly copy = input.required<SaveCopy>();
  /** The slot as it is now. */
  readonly slot = input.required<SaveSlot | null>();
  /** Unix seconds. */
  readonly now = input.required<number>();
  /** Another save of the slot is from the same minute. */
  readonly needsSeconds = input.required<boolean>();
  /** Going back is not possible now. The page says why in `#saves-blocked`. */
  readonly isBlocked = input.required<boolean>();

  readonly goBack = output<void>();
  readonly named = output<void>();
  readonly nameRemoved = output<void>();
  readonly deleted = output<void>();

  private readonly goBackButton = viewChild<ElementRef<HTMLElement>>('goBackButton');
  private readonly menuButton = viewChild<ElementRef<HTMLElement>>('menuButton');

  protected readonly time = computed(() => formatTime(this.copy().madeAt, this.needsSeconds()));
  /** With the day, as screen readers can list the buttons without the headings. */
  protected readonly moment = computed(() =>
    formatMoment(this.copy().madeAt, this.now(), this.needsSeconds()),
  );
  protected readonly timeSince = computed(() => formatTimeSince(this.copy().madeAt, this.now()));
  protected readonly facts = computed(() => describeCopy(this.copy()));
  protected readonly progress = computed(() => describeProgress(this.copy()));
  protected readonly reason = computed(() => describeReason(this.copy().reason));
  protected readonly otherDifficulty = computed(() =>
    describeOtherDifficulty(this.copy(), this.slot()),
  );

  constructor() {
    rescueFocusOnChange(
      inject(Injector),
      () => this.copy().isInFolder,
      () => this.goBackButton()?.nativeElement === document.activeElement,
      () => this.menuButton()?.nativeElement,
    );
  }
}
