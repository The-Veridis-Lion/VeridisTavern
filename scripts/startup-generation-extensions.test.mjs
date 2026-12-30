import assert from 'node:assert/strict';
import test from 'node:test';
import { startupGenerationInterceptors } from '../src/scripts/util/startup-generation-extensions.js';
test('declared generation interceptor starts ahead of APP_READY, unrelated and disabled packages remain deferred',()=>{
 const names=['third-party/hide','third-party/disabled','third-party/ui','third-party/unknown','third-party/blank'];
 const manifests={'third-party/hide':{generate_interceptor:'HideHelper_interceptGeneration',loading_order:14,requires:[]},
  'third-party/disabled':{generate_interceptor:'disabledCallback'},'third-party/ui':{js:'ui.js'},
  'third-party/blank':{generate_interceptor:' '}};
 assert.deepEqual(startupGenerationInterceptors(names,manifests,['third-party/disabled']),['third-party/hide']);
 assert.deepEqual(startupGenerationInterceptors(names,manifests,['third-party/hide','third-party/disabled']),[]);
});
