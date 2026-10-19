import React from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './styles.css';

function mountApp() {
	const container = document.getElementById('root');
	if (!container) {
		console.error('[HybridLimiter UI] Missing #root mount node');
		return;
	}

	createRoot(container).render(<App />);
}

if (document.readyState === 'loading') {
	window.addEventListener('DOMContentLoaded', mountApp, { once: true });
} else {
	mountApp();
}
