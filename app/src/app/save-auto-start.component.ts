import { ChangeDetectionStrategy, Component, OnInit, inject } from '@angular/core';
import { IconComponent } from './icon.component';
import { NotificationStore } from './notification.store';
import { SavesStore } from './saves.store';

/** Ways to have SnowMan copy saves also when the player starts the game elsewhere. */
@Component({
  selector: 'app-save-auto-start',
  imports: [IconComponent],
  template: `
    <p class="text-sm">
      SnowMan can only copy saves while it runs. If you do not always start the game from SnowMan,
      let it start by itself. It then has no window and changes no mods.
    </p>
    @if (saves.autoStart()?.steamLaunchOption; as line) {
      <div>
        <label class="font-semibold" for="steam-launch-option"
          >Start with the game from Steam</label
        >
        <ol id="steam-launch-steps" class="ml-5 list-decimal text-sm">
          <li>Copy this line.</li>
          <li>Right-click SnowRunner in Steam and choose Properties.</li>
          <li>Paste the line under Launch options.</li>
        </ol>
        <div class="mt-2 flex gap-2">
          <input
            #launchOption
            id="steam-launch-option"
            type="text"
            class="input input-sm input-bordered min-w-0 flex-1 font-mono text-xs"
            readonly
            aria-describedby="steam-launch-steps"
            [value]="line"
            (focus)="launchOption.select()"
          />
          <button
            type="button"
            class="btn btn-outline btn-sm"
            aria-label="Copy the line for Steam"
            (click)="copy(launchOption)"
          >
            <app-icon name="copy" /> Copy
          </button>
        </div>
      </div>
    }
    @if (saves.autoStart()?.epicStarters; as starters) {
      @for (starter of starters; track starter.installationId) {
        <label class="flex items-start gap-3" [class.cursor-pointer]="!starter.problem">
          <input
            #withGame
            type="checkbox"
            role="switch"
            class="toggle toggle-primary toggle-sm mt-0.5 shrink-0"
            [checked]="starter.isOn"
            [disabled]="!!starter.problem"
            (change)="toggleGame(starter.installationId, withGame)"
          />
          <span class="min-w-0 break-words">
            <span class="font-semibold"
              >Start with the game from {{ starters.length > 1 ? starter.name : 'Epic' }}</span
            >
            @if (starter.problem) {
              <span class="block text-sm font-semibold">{{ starter.problem }}</span>
            }
            @if ($first) {
              <span class="block text-sm text-base-content/80">
                Puts a small file (version.dll) into the game’s folder, which starts SnowMan without
                a window whenever the game starts. Nothing runs while you do not play. Switching it
                off removes the file. An antivirus program may ask about it.
              </span>
            }
          </span>
        </label>
      }
    }
    <label class="flex cursor-pointer items-start gap-3">
      <input
        #withWindows
        type="checkbox"
        role="switch"
        class="toggle toggle-primary toggle-sm mt-0.5 shrink-0"
        [checked]="!!saves.autoStart()?.isStartedWithWindows"
        [disabled]="!saves.autoStart()"
        (change)="toggleWindows(withWindows)"
      />
      <span>
        <span class="font-semibold">Start with Windows</span>
        <span class="block text-sm text-base-content/80">
          SnowMan then waits without a window until you play, whichever store the game is from.
        </span>
      </span>
    </label>
  `,
  host: { class: 'grid grid-cols-[minmax(0,1fr)] gap-4' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SaveAutoStartComponent implements OnInit {
  protected readonly saves = inject(SavesStore);
  private readonly notifications = inject(NotificationStore);

  ngOnInit(): void {
    void this.saves.loadAutoStart();
  }

  protected async copy(field: HTMLInputElement): Promise<void> {
    try {
      await navigator.clipboard.writeText(field.value);
      this.notifications.success('Copied. Now paste it into the launch options in Steam.');
    } catch {
      field.focus();
      this.notifications.error('The clipboard is not available. Copy the selected line yourself.');
    }
  }

  protected async toggleGame(installationId: string, checkbox: HTMLInputElement): Promise<void> {
    await this.saves.setStartWithGame(installationId, this.takeChoice(checkbox));
  }

  protected async toggleWindows(checkbox: HTMLInputElement): Promise<void> {
    await this.saves.setStartWithWindows(this.takeChoice(checkbox));
  }

  /** The switch follows the store, so a refused change never leaves it showing the wrong state. */
  private takeChoice(checkbox: HTMLInputElement): boolean {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    return isOn;
  }
}
