<script lang="ts">
  import Icon from './Icon.svelte';
  export let projectName:string;
  export let heading:string;
  export let en:boolean;
  export let navigate:(key:string)=>void;
</script>
<nav class="sys-breadcrumb od-cluster" aria-label={en?'Breadcrumb':'Jejak navigasi'}>
  <button class="btn text-link" data-action="route" data-value="projects" on:click={()=>navigate('projects')}><span>{en?'Projects':'Proyek'}</span></button>
  <Icon name="chevron-right" size={13}/><span>{projectName}</span><Icon name="chevron-right" size={13}/><span aria-current="page">{heading}</span>
</nav>
