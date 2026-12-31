/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import '@ifc-lite/brand/fonts.css';
import '@ifc-lite/brand/tokens.css';
import '@ifc-lite/brand/base.css';
import './styles/base.css';
import './styles/stage.css';
import './styles/hero.css';
import './styles/panel.css';
import './styles/sections.css';
import './styles/bench.css';
import './styles/paper.css';
import './styles/gallery.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app.js';

const root = document.getElementById('root');
if (!root) throw new Error('The page has no root element');
createRoot(root).render(<StrictMode><App /></StrictMode>);
