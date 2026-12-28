import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import { CatalogStore } from './catalog.store';
import { NotificationStore } from './notification.store';

const API_KEY_PAGE = 'https://mod.io/me/access';

/** Connects SnowMan to mod.io, by email code or by API key. */
@Component({
  selector: 'app-modio-account-panel',
  templateUrl: './modio-account-panel.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModioAccountPanelComponent {
  protected readonly store = inject(AppStateStore);
  private readonly catalog = inject(CatalogStore);
  private readonly notifications = inject(NotificationStore);

  protected readonly account = computed(() => this.store.state()?.account);
  /** mod.io only sends codes to applications that identify themselves with a key. */
  protected readonly canUseEmail = computed(
    () => !!this.account()?.hasApiKey || !!this.account()?.hasBuiltInKey,
  );
  /** The address a code was sent to, or empty before that. */
  protected readonly codeSentTo = signal('');

  protected async sendCode(event: Event, email: string): Promise<void> {
    event.preventDefault();
    const address = email.trim();
    if (address && (await this.store.requestEmailCode(address))) {
      this.codeSentTo.set(address);
    }
  }

  protected async verifyCode(event: Event, code: string): Promise<void> {
    event.preventDefault();
    if (code.trim() && (await this.store.exchangeEmailCode(this.codeSentTo(), code.trim()))) {
      this.codeSentTo.set('');
      this.notifications.success('Signed in to mod.io.');
      void this.catalog.sync();
    }
  }

  protected async saveKey(event: Event, input: HTMLInputElement): Promise<void> {
    event.preventDefault();
    const key = input.value.trim();
    if (key && (await this.store.setApiKey(key))) {
      input.value = '';
      this.notifications.success('API key saved.');
      void this.catalog.sync();
    }
  }

  protected openKeyPage(): void {
    void this.store.openUrl(API_KEY_PAGE);
  }
}
