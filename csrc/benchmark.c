#include "benchmark.h"
#include <OpenGL/gl3.h>
#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <mach/mach.h>
#include <malloc/malloc.h>
#include "input.h"

typedef struct Sample {
    double update, prepare, submit, frame, gpu, elapsed;
    size_t visible, candidates, joints, bytes, active_simulations;
    size_t instance_bytes, joint_bytes, grid_bytes, light_bytes, shadow_bytes;
    uint64_t model_draw_calls, submitted_triangles, shadow_draw_calls, shadow_triangles;
    IoWorkerStats worker;
    unsigned int phase;
    IoVec3 actor_position, camera_target;
    bool memory_sampled;
    uint64_t resident_bytes, heap_live_bytes, heap_live_blocks, buffer_growths;
    size_t texture_bytes;
} Sample;

static double now_ms(void) {
    return (double)SDL_GetPerformanceCounter()*1000./(double)SDL_GetPerformanceFrequency();
}

static int compare_double(const void *a,const void *b) {
    double x=*(const double *)a,y=*(const double *)b;
    return (x>y)-(x<y);
}

static void json_string(FILE *file,const char *text) {
    fputc('"',file);
    for(const unsigned char *p=(const unsigned char *)text;*p;p++) {
        if(*p=='"'||*p=='\\')fputc('\\',file);
        if(*p<32)fprintf(file,"\\u%04x",*p);else fputc(*p,file);
    }
    fputc('"',file);
}

static void summary(FILE *file,const char *name,double *values,unsigned int count) {
    double sum=0.;
    for(unsigned int i=0;i<count;i++)sum+=values[i];
    qsort(values,count,sizeof(*values),compare_double);
    fprintf(file,"\"%s\":{\"mean\":%.6f,\"p50\":%.6f,\"p95\":%.6f,\"p99\":%.6f,\"max\":%.6f}",
            name,sum/count,values[(size_t)ceil(count*0.50)-1],values[(size_t)ceil(count*0.95)-1],
            values[(size_t)ceil(count*0.99)-1],values[count-1]);
}

static uint64_t growths(const Renderer *r) {
    return r->instances.growths+r->grid.growths+r->joints.growths+r->lights.growths+r->light_tiles.growths+r->grass_grid.growths+
           r->shadow_instances.growths+r->shadow_joints.growths+
           r->ledger.records_gpu.growths+r->ledger.draw_gpu.growths;
}

// Reset to the authored follow view before each camera setup. Movement is
// provided independently by the navigation-controlled benchmark actor.
static bool walkthrough_view(IoApp *app, unsigned int phase) {
    static const float yaw[] = {0.f, 1.570796327f, 3.141592654f, -1.570796327f};
    static const float pitch[] = {-0.2f, -0.35f, 0.15f, -0.15f};
    static const float zoom[] = {0.f, -4.f, 3.f, -8.f};
    if (!io_app_dispatch(app,(IoAction){.kind=IO_ACTION_RESET_VIEW})) return false;
    if (!io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=yaw[phase],.y=pitch[phase]})) return false;
    return zoom[phase] == 0.f || io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=zoom[phase]});
}

static bool sample_memory(Sample *sample) {
    mach_task_basic_info_data_t info;
    mach_msg_type_number_t count=MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count)!=KERN_SUCCESS) return false;
    malloc_statistics_t stats;
    malloc_zone_statistics(malloc_default_zone(), &stats);
    sample->memory_sampled=true;
    sample->resident_bytes=(uint64_t)info.resident_size;
    sample->heap_live_bytes=(uint64_t)stats.size_in_use;
    sample->heap_live_blocks=(uint64_t)stats.blocks_in_use;
    return true;
}

// Preview runs a separate world; inspection after measurement holds the measured world.
static int inspect_scene(SDL_Window *window,Renderer *r,IoApp *app,double seconds,bool animate,bool hud) {
    SDL_GL_SetSwapInterval(1);
    SDL_SetWindowTitle(window,animate?"io | Preview: Enter to benchmark, Esc to stop":
                                     "io | Benchmark complete: inspect with mouse, Enter for next, Esc to stop");
    double started=now_ms(),previous=started;
    r->frame_uploaded=false;
    hud_reset(&r->hud);
    while(seconds==0. || now_ms()-started<seconds*1000.) {
        SDL_Event event;
        while(SDL_PollEvent(&event)) {
            if(event.type==SDL_QUIT || (event.type==SDL_KEYDOWN && event.key.keysym.sym==SDLK_ESCAPE))return -1;
            if(event.type==SDL_KEYDOWN && (event.key.keysym.sym==SDLK_RETURN || event.key.keysym.sym==SDLK_KP_ENTER))return 1;
            IoAction action;
            if(input_translate(&event,&action)==INPUT_ACTION)io_app_dispatch(app,action);
        }
        double now=now_ms();
        if(animate)io_app_update(app,(float)((now-previous)/1000.));
        previous=now;
        int w,h,dw,dh;
        SDL_GetWindowSize(window,&w,&h);SDL_GL_GetDrawableSize(window,&dw,&dh);
        if(SDL_GetWindowFlags(window)&SDL_WINDOW_MINIMIZED){SDL_Delay(16);continue;}
        IoFrame frame;
        if(!renderer_resize(r,w,h,dw,dh) || !io_app_set_viewport(app,io_app_active_camera(app),w,h) ||
           !io_app_frame(app,io_app_active_camera(app),&frame) || !renderer_draw(r,&frame))return -2;
        if(hud && !renderer_draw_hud(r))return -2;
        SDL_GL_SwapWindow(window);
        if(SDL_GL_GetSwapInterval()==0)SDL_Delay(16);
        if(hud)hud_presented(&r->hud,now_ms()/1000.,NULL);
    }
    return 0;
}

int benchmark_run(SDL_Window *window,Renderer *r,IoApp *app,const BenchmarkOptions *options) {
    unsigned int count=options->frames;
    if(!count || count>10000 || options->warmup>10000)return 1;
    if(options->watch) {
        IoApp *preview=io_app_new();
        if(!preview)return 1;
        if(!options->scene_distance)io_app_set_render_distance(preview,io_app_active_camera(preview),20000.f);
        int result=inspect_scene(window,r,preview,3.,true,options->hud);
        io_app_free(preview);
        r->frame_uploaded=false;
        if(result<0)return result==-1?130:1;
    }
    int interval=options->vsync?1:0;
    if(SDL_GL_SetSwapInterval(interval)!=0 || SDL_GL_GetSwapInterval()!=interval) {
        fprintf(stderr,"Benchmark requires swap interval %d: %s\n",interval,SDL_GetError());return 1;
    }
    SDL_SetWindowTitle(window,"io | Measuring benchmark (uncapped); Esc to stop");
    hud_reset(&r->hud);
    GLint bits=0;
    glGetQueryiv(GL_TIME_ELAPSED,GL_QUERY_COUNTER_BITS,&bits);
    if(bits==0){fprintf(stderr,"GPU timer queries unavailable\n");return 1;}
    Sample *samples=calloc(count,sizeof(*samples));
    GLuint *queries=calloc(count,sizeof(*queries));
    double *values=malloc(count*sizeof(*values));
    bool ok=false;
    bool cancelled=false;
    if(!samples||!queries||!values)goto cleanup;
    glGenQueries((GLsizei)count,queries);
    int width,height,dw,dh;
    SDL_GetWindowSize(window,&width,&height);SDL_GL_GetDrawableSize(window,&dw,&dh);
    if(!renderer_resize(r,width,height,dw,dh) ||
       !io_app_set_viewport(app,io_app_active_camera(app),width,height) ||
       (!options->scene_distance && !io_app_set_render_distance(app,io_app_active_camera(app),20000.f)))goto cleanup;
    double started=0.;
    uint64_t initial_growths=0;
    unsigned int last_phase=UINT32_MAX;
    for(unsigned int i=0;i<options->warmup+count;i++) {
        SDL_Event event;
        while(SDL_PollEvent(&event)) {
            if(event.type==SDL_QUIT || (event.type==SDL_KEYDOWN && event.key.keysym.sym==SDLK_ESCAPE)){
                cancelled=true;goto cleanup;
            }
        }
        int w,h,pw,ph;
        SDL_GetWindowSize(window,&w,&h);SDL_GL_GetDrawableSize(window,&pw,&ph);
        if(w!=width || h!=height || pw!=dw || ph!=dh ||
           (SDL_GetWindowFlags(window)&SDL_WINDOW_MINIMIZED)) {
            fprintf(stderr,"Benchmark interrupted by viewport change\n");goto cleanup;
        }
        bool measuring=i>=options->warmup;
        unsigned int index=measuring?i-options->warmup:0;
        unsigned int phase=options->walkthrough && measuring ? (unsigned int)((uint64_t)index*4/count) : 0;
        if(options->walkthrough && phase!=last_phase) {
            if(!walkthrough_view(app,phase)){fprintf(stderr,"Cannot set walkthrough camera phase %u\n",phase);goto cleanup;}
            last_phase=phase;
        }
        if(i==options->warmup) {
            // Drain warm-up work once; never force a GPU finish inside measured frames.
            glFinish();started=now_ms();initial_growths=growths(r);
        }
        double a=now_ms();
        if(options->orbit && !io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=0.012f}))goto cleanup;
        io_app_update(app,1.f/60.f);
        double b=now_ms();
        IoFrame frame;
        if(!io_app_frame(app,io_app_active_camera(app),&frame))goto cleanup;
        double c=now_ms();
        if(measuring)glBeginQuery(GL_TIME_ELAPSED,queries[index]);
        bool drawn=renderer_draw(r,&frame);
        if(drawn && options->hud)drawn=renderer_draw_hud(r);
        if(measuring)glEndQuery(GL_TIME_ELAPSED);
        if(!drawn)goto cleanup;
        double d=now_ms();
        SDL_GL_SwapWindow(window);
        if(options->hud)hud_presented(&r->hud,now_ms()/1000.,NULL);
        double e=now_ms();
        if(measuring){samples[index]=(Sample){
            .update=b-a,.prepare=c-b,.submit=d-c,.frame=e-a,.elapsed=e-started,
            .visible=frame.instance_count,.candidates=(size_t)frame.candidates,
            .active_simulations=(size_t)frame.active_simulations,
            .joints=frame.joint_count,.bytes=r->last_upload_bytes,
            .instance_bytes=r->last_instance_upload_bytes,.joint_bytes=r->last_joint_upload_bytes,
            .grid_bytes=r->last_grid_upload_bytes,.model_draw_calls=r->last_model_draw_calls,
            .submitted_triangles=r->last_submitted_triangles,
            .light_bytes=r->last_light_upload_bytes,.shadow_bytes=r->last_shadow_upload_bytes,
            .shadow_draw_calls=r->last_shadow_draw_calls,.shadow_triangles=r->last_shadow_triangles,
        };if(options->realtime&&!io_app_worker_stats(app,&samples[index].worker))goto cleanup;}
        if(measuring && options->walkthrough) {
            IoItemState actor;
            if(!io_app_item_state(app,options->walkthrough_actor,&actor)) {
                fprintf(stderr,"Walkthrough actor not found\n");goto cleanup;
            }
            samples[index].phase=phase;
            samples[index].actor_position=actor.anchor;
            samples[index].camera_target=frame.target;
            samples[index].buffer_growths=growths(r)-initial_growths;
            samples[index].texture_bytes=r->texture_bytes;
            if(index%60==0 && !sample_memory(&samples[index])) {
                fprintf(stderr,"Cannot sample process memory\n");goto cleanup;
            }
        }
    }
    // Results are collected after submission, so querying cannot serialize every frame.
    for(unsigned int i=0;i<count;i++) {
        GLuint64 ns=0;
        glGetQueryObjectui64v(queries[i],GL_QUERY_RESULT,&ns);
        samples[i].gpu=(double)ns/1000000.;
    }
    double elapsed=now_ms()-started;
    if(glGetError()!=GL_NO_ERROR)goto cleanup;
    FILE *file=fopen(options->output,"w");
    if(!file){perror(options->output);goto cleanup;}
    GLint msaa=0;glGetIntegerv(GL_SAMPLES,&msaa);
    struct rusage usage={0};getrusage(RUSAGE_SELF,&usage);
    fprintf(file,"{\n\"schema\":1,\"frames\":%u,\"warmup\":%u,\"fixed_dt\":0.016666667,"
            "\"orbit\":%s,\"watch\":%s,\"swap_interval\":%d,\"logical_size\":[%d,%d],\"drawable_size\":[%d,%d],\"msaa\":%d,\n",
            count,options->warmup,options->orbit?"true":"false",options->watch?"true":"false",interval,width,height,dw,dh,msaa);
    fprintf(file,"\"initial_view_orbit_degrees\":[%.3f,%.3f],\n",options->view_yaw_degrees,options->view_pitch_degrees);
    if(options->view_target_set)fprintf(file,"\"initial_view_target\":[%.3f,%.3f,%.3f],\n",options->view_target.x,options->view_target.y,options->view_target.z);
    fprintf(file,"\"realtime_worker\":%s,\n",options->realtime?"true":"false");
    if(options->walkthrough)fprintf(file,"\"walkthrough_actor\":%" PRIu64 ",\"memory_sampling_interval_frames\":60,\n",options->walkthrough_actor);
    fprintf(file,"\"renderer\":");json_string(file,(const char *)glGetString(GL_RENDERER));
    fprintf(file,",\"hud\":%s",options->hud?"true":"false");
    fprintf(file,",\"simulation_tick_hz\":%u",io_app_tick_hz(app));
    fprintf(file,",\"scene_distance\":%s",options->scene_distance?"true":"false");
    fprintf(file,",\"gl_version\":");json_string(file,(const char *)glGetString(GL_VERSION));
    fprintf(file,",\"scene\":");json_string(file,getenv("IO_SCENE")?getenv("IO_SCENE"):"default");
    fprintf(file,",\n\"throughput_fps\":%.4f,\"wall_ms_including_gpu_drain\":%.4f,"
            "\"peak_process_rss_bytes\":%ld,\"dynamic_capacity_bytes\":%zu,\"measured_capacity_growths\":%" PRIu64 ",\n",
            count*1000./elapsed,elapsed,usage.ru_maxrss,
            r->instances.capacity+r->grid.capacity+r->joints.capacity+r->lights.capacity+r->light_tiles.capacity+r->grass_grid.capacity+
            r->shadow_instances.capacity+r->shadow_joints.capacity+
            r->ledger.records_gpu.capacity+r->ledger.draw_gpu.capacity,growths(r)-initial_growths);
    fprintf(file,"\"timings_ms\":{");
    const char *names[]={"update","prepare","submit","frame","gpu"};
    for(int field=0;field<5;field++) {
        for(unsigned int i=0;i<count;i++) {
            Sample s=samples[i];
            values[i]=field==0?s.update:field==1?s.prepare:field==2?s.submit:field==3?s.frame:s.gpu;
        }
        if(field)fputc(',',file);
        summary(file,names[field],values,count);
    }
    fprintf(file,"},\n\"samples\":[\n");
    for(unsigned int i=0;i<count;i++) {
        Sample s=samples[i];
        fprintf(file,"%s{\"update_ms\":%.6f,\"prepare_ms\":%.6f,\"submit_ms\":%.6f,\"frame_ms\":%.6f,"
                "\"gpu_ms\":%.6f,\"visible\":%zu,\"candidates\":%zu,\"active_simulations\":%zu,\"joints\":%zu,\"upload_bytes\":%zu,"
                "\"instance_upload_bytes\":%zu,\"joint_upload_bytes\":%zu,\"grid_upload_bytes\":%zu,"
                "\"model_draw_calls\":%" PRIu64 ",\"submitted_triangles\":%" PRIu64 ","
                "\"light_upload_bytes\":%zu,\"shadow_upload_bytes\":%zu,\"shadow_draw_calls\":%" PRIu64 ",\"shadow_triangles\":%" PRIu64 ","
                "\"worker_tick\":%" PRIu64 ",\"worker_overruns\":%" PRIu64 ",\"worker_simulation_ms\":%.6f,\"worker_snapshot_ms\":%.6f,\"worker_snapshot_age_ms\":%.6f,\"worker_status\":%u",
                i?",\n":"",s.update,s.prepare,s.submit,s.frame,s.gpu,s.visible,s.candidates,s.active_simulations,s.joints,s.bytes,
                s.instance_bytes,s.joint_bytes,s.grid_bytes,s.model_draw_calls,s.submitted_triangles,
                s.light_bytes,s.shadow_bytes,s.shadow_draw_calls,s.shadow_triangles,
                s.worker.tick,s.worker.overruns,s.worker.simulation_ms,s.worker.snapshot_ms,s.worker.snapshot_age_ms,s.worker.status);
        if(options->walkthrough) {
            fprintf(file,",\"elapsed_ms\":%.6f,\"phase\":%u,\"actor_position\":[%.6f,%.6f,%.6f],\"camera_target\":[%.6f,%.6f,%.6f],\"buffer_growths\":%" PRIu64 ",\"texture_bytes\":%zu",
                s.elapsed,s.phase,s.actor_position.x,s.actor_position.y,s.actor_position.z,s.camera_target.x,s.camera_target.y,s.camera_target.z,s.buffer_growths,s.texture_bytes);
            if(s.memory_sampled)fprintf(file,",\"resident_bytes\":%" PRIu64 ",\"default_heap_live_bytes\":%" PRIu64 ",\"default_heap_live_blocks\":%" PRIu64,
                s.resident_bytes,s.heap_live_bytes,s.heap_live_blocks);
        }
        fputc('}',file);
    }
    fprintf(file,"\n]}\n");
    bool wrote=ferror(file)==0;
    ok=fclose(file)==0 && wrote;
    if(ok)fprintf(stderr,"Benchmark: %.1f fps, %u measured frames; %s\n",count*1000./elapsed,count,options->output);
    if(ok && options->watch) {
        fprintf(stderr,"Results saved. Enter continues; Esc stops the sweep.\n");
        int result=inspect_scene(window,r,app,0.,false,options->hud);
        cancelled=result==-1;
        if(result==-2)ok=false;
    }
cleanup:
    if(queries && queries[0])glDeleteQueries((GLsizei)count,queries);
    free(samples);free(queries);free(values);
    return cancelled?130:ok?0:1;
}
