import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { IconComponent, type IconName } from './icon.component';
import { SessionPanelComponent } from './session-panel.component';

interface NavigationItem {
  path: string;
  label: string;
  icon: IconName;
}

const NAVIGATION: NavigationItem[] = [
  { path: '/installed', label: 'Installed', icon: 'package' },
  { path: '/online', label: 'Online', icon: 'globe' },
  { path: '/profiles', label: 'Profiles', icon: 'layers' },
  { path: '/settings', label: 'Settings', icon: 'settings' },
  { path: '/help', label: 'Help', icon: 'help' },
];

@Component({
  selector: 'app-sidebar',
  imports: [IconComponent, RouterLink, RouterLinkActive, SessionPanelComponent],
  templateUrl: './app-sidebar.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppSidebarComponent {
  protected readonly store = inject(AppStateStore);
  protected readonly navigation = NAVIGATION;
  protected readonly profiles = computed(() => this.store.state()?.profiles ?? []);
  protected readonly activeProfileId = computed(() => this.store.state()?.activeProfileId ?? '');
  protected readonly isLaunching = computed(() => this.store.isPending('launch_game'));

  protected async selectProfile(select: HTMLSelectElement): Promise<void> {
    if (!(await this.store.selectProfile(select.value))) {
      select.value = this.activeProfileId();
    }
  }
}
