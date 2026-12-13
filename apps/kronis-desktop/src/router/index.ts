import { createMemoryHistory, createRouter, Router } from 'vue-router';
import Home from '../views/Home.vue';
import Graph from '../views/Graph.vue';
import History from '../views/History.vue';
import Analysis from '../views/Analysis.vue';
import Fitness from '../views/Fitness.vue';
import Mesh from '../views/Mesh.vue';

const routes = [
  { path: '/', name: 'Home', component: Home },
  { path: '/graph', name: 'Graph', component: Graph },
  { path: '/history', name: 'History', component: History },
  { path: '/analysis', name: 'Analysis', component: Analysis },
  { path: '/fitness', name: 'Fitness', component: Fitness },
  { path: '/mesh', name: 'Mesh', component: Mesh },
];

const router: Router = createRouter({
  history: createMemoryHistory(),
  routes,
});

export default router;
