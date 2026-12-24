const THEME_KEY = 'diformat_theme';

class ThemeStore {
	mode = $state<'light' | 'dark'>('light');

	init() {
		if (typeof document === 'undefined') return;
		this.mode = document.documentElement.classList.contains('dark') ? 'dark' : 'light';
	}

	toggle() {
		this.set(this.mode === 'dark' ? 'light' : 'dark');
	}

	set(next: 'light' | 'dark') {
		this.mode = next;
		if (typeof document !== 'undefined') {
			document.documentElement.classList.toggle('dark', next === 'dark');
		}
		if (typeof localStorage !== 'undefined') {
			localStorage.setItem(THEME_KEY, next);
		}
	}
}

export const theme = new ThemeStore();
