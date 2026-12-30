#include <SDL2/SDL.h>
#include <OpenGL/gl3.h>
#include <string.h>
#include <inttypes.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
#include <unistd.h>

#include "io.h"
#include "renderer.h"
#include "frame_pacing.h"
#include "input.h"
#include "benchmark.h"
#include "editor_ui.h"
#include "workbench_ui.h"
#include "attention_ui.h"

static bool parse_count(const char *text,unsigned int *out) {
    char *end=NULL;
    unsigned long value=strtoul(text,&end,10);
    if(end==text || *end || value>10000)return false;
    *out=(unsigned int)value;return true;
}

static bool capture_smoke_frame(int width,int height,const char *path) {
    size_t stride=(size_t)width*3;
    unsigned char *pixels=malloc(stride*(size_t)height);
    if(!pixels)return false;
    glPixelStorei(GL_PACK_ALIGNMENT,1);
    glReadPixels(0,0,width,height,GL_RGB,GL_UNSIGNED_BYTE,pixels);
    size_t lit=0;
    for(size_t i=0;i<stride*(size_t)height;i+=3)if(pixels[i]>30)lit++;
    bool ok=glGetError()==GL_NO_ERROR && lit>100;
    FILE *file=fopen(path,"wb");
    if(file){
        fprintf(file,"P6\n%d %d\n255\n",width,height);
        for(int y=height-1;y>=0;y--)fwrite(pixels+(size_t)y*stride,1,stride,file);
        fclose(file);
    }
    free(pixels);
    fprintf(stderr,"Framebuffer readback: %zu lit pixels\n",lit);
    return ok;
}

/* Optional local MCP preview. Atomic replacement keeps readers off partial frames. */
static void capture_live_frame(int width,int height,const char *path) {
    if(width<=0 || height<=0 || width>8192 || height>8192)return;
    size_t stride=(size_t)width*3;
    unsigned char *pixels=malloc(stride*(size_t)height);
    if(!pixels)return;
    glPixelStorei(GL_PACK_ALIGNMENT,1);
    glReadPixels(0,0,width,height,GL_RGB,GL_UNSIGNED_BYTE,pixels);
    size_t len=strlen(path)+32;
    char *temporary=malloc(len);
    if(temporary){
        snprintf(temporary,len,"%s.%ld.tmp",path,(long)getpid());
        FILE *file=fopen(temporary,"wb");
        if(file){
            bool ok=fprintf(file,"P6\n%d %d\n255\n",width,height)>0;
            for(int y=height-1;ok && y>=0;y--)ok=fwrite(pixels+(size_t)y*stride,1,stride,file)==stride;
            if(fclose(file)!=0)ok=false;
            if(ok)rename(temporary,path);else remove(temporary);
        }
        free(temporary);
    }
    free(pixels);
}

static bool create_window(SDL_Window **window, SDL_GLContext *context, int display, bool fullscreen, bool eco) {
    if (display < 0 || display >= SDL_GetNumVideoDisplays()) {
        fprintf(stderr, "Display index %d unavailable; found %d displays\n", display, SDL_GetNumVideoDisplays());
        return false;
    }
    const int sample_counts[] = {4, 2, 0};
    for (size_t i = 0; i < sizeof(sample_counts) / sizeof(sample_counts[0]); i += 1) {
        int samples = sample_counts[i];
        if (eco && samples > 2) continue;
        if (SDL_GL_SetAttribute(SDL_GL_MULTISAMPLEBUFFERS, samples > 0 ? 1 : 0) != 0 ||
            SDL_GL_SetAttribute(SDL_GL_MULTISAMPLESAMPLES, samples) != 0) {
            fprintf(stderr, "Cannot request %dx MSAA: %s\n", samples, SDL_GetError());
            continue;
        }
        *window = SDL_CreateWindow(
            "io", SDL_WINDOWPOS_CENTERED_DISPLAY(display), SDL_WINDOWPOS_CENTERED_DISPLAY(display), 1280, 800,
            SDL_WINDOW_OPENGL | SDL_WINDOW_RESIZABLE | (eco ? 0 : SDL_WINDOW_ALLOW_HIGHDPI) |
                (fullscreen ? SDL_WINDOW_FULLSCREEN_DESKTOP : 0)
        );
        if (*window != NULL) {
            *context = SDL_GL_CreateContext(*window);
            if (*context != NULL) {
                return true;
            }
        }
        fprintf(stderr, "OpenGL startup with %d samples failed: %s\n", samples, SDL_GetError());
        if (*window != NULL) {
            SDL_DestroyWindow(*window);
            *window = NULL;
        }
    }
    return false;
}

typedef struct {
    bool synced, fallback;
    GLsync previous, oldest;
} Presentation;

static void set_pacing(Presentation *p, bool sync) {
    int interval = sync ? 1 : 0;
    int result = SDL_GL_SetSwapInterval(interval);
    int actual = SDL_GL_GetSwapInterval();
    if (actual != interval) {
        fprintf(stderr, "Requested swap interval %d, got %d%s%s\n", interval, actual,
                result ? ": " : "", result ? SDL_GetError() : "");
    }
    p->synced = actual != 0;
    p->fallback = sync && !p->synced;
}

// Bound GPU work before sampling input. The most recent frame can still be
// executing while the CPU builds the next one. No timer or busy wait.
static bool wait_for_frame_slot(Presentation *p) {
    if (!p->oldest) return true;
    // Let the window pump events again after a long driver stall.
    GLenum state = glClientWaitSync(p->oldest, GL_SYNC_FLUSH_COMMANDS_BIT, 100000000ULL);
    glDeleteSync(p->oldest);
    p->oldest = NULL;
    return state != GL_WAIT_FAILED;
}

int main(int argc, char **argv) {
    bool smoke=false;
    bool capture=false;
    bool single_thread=false;
    bool vsync=false, eco=false;
    unsigned max_fps=0;
    bool show_hud=true;
    bool editor=false;
    bool workbench=false;uint16_t workbench_port=3764;
    bool animation_preview=false, speed_drag=false;
    float preview_speed=0.25f;
    double capture_at=0.;
    bool view_target_set=false;IoVec3 view_target={0};
    int display=0; bool fullscreen=false;
    BenchmarkOptions benchmark={.frames=600,.warmup=120};
    for(int i=1;i<argc;i++){
        if(strcmp(argv[i],"--smoke-test")==0)smoke=true;
        else if(strcmp(argv[i],"--fullscreen")==0)fullscreen=true;
        else if(strcmp(argv[i],"--display")==0 && i+1<argc){
            unsigned int value;if(!parse_count(argv[++i],&value) || value>1000){fprintf(stderr,"Invalid display index\n");return 1;}display=(int)value;
        }
        else if(strcmp(argv[i],"--single-thread")==0)single_thread=true;
        else if(strcmp(argv[i],"--vsync")==0)vsync=true;
        else if(strcmp(argv[i],"--eco")==0)eco=true;
        else if(strcmp(argv[i],"--max-fps")==0){
            if(i+1>=argc || !parse_count(argv[++i],&max_fps) || max_fps<10 || max_fps>1000){
                fprintf(stderr,"Expected --max-fps 10..1000\n");return 1;
            }
        }
        else if(strcmp(argv[i],"--editor")==0)editor=true;
        else if(strcmp(argv[i],"--workbench")==0)workbench=true;
        else if(strcmp(argv[i],"--editor-port")==0 && i+1<argc){char *end=NULL;unsigned long p=strtoul(argv[++i],&end,10);if(end==argv[i]||*end||p>65535){fprintf(stderr,"Invalid editor port\n");return 1;}workbench_port=(uint16_t)p;}
        else if(strcmp(argv[i],"--swing-inspector")==0){
            animation_preview=true;
            if(setenv("IO_SCENE","assets/weapon-animations/swing-inspector.json",1)!=0){perror("IO_SCENE");return 1;}
        }
        else if(strcmp(argv[i],"--no-hud")==0)show_hud=false;
        else if(strcmp(argv[i],"--joint-guides")==0 && i+1<argc){
            if(setenv("IO_JOINT_GUIDES",argv[++i],1)!=0){perror("IO_JOINT_GUIDES");return 1;}
        }else if(strcmp(argv[i],"--physical-reactions")==0 && i+1<argc){
            if(setenv("IO_PHYSICAL_REACTIONS",argv[++i],1)!=0){perror("IO_PHYSICAL_REACTIONS");return 1;}
        }
        else if(strcmp(argv[i],"--tick-hz")==0 && i+1<argc){
            unsigned int hz;
            if(!parse_count(argv[++i],&hz) || hz<4 || hz>1000){
                fprintf(stderr,"Tick rate must be an integer within 4..1000 Hz\n");return 1;
            }
            if(setenv("IO_TICK_HZ",argv[i],1)!=0){perror("IO_TICK_HZ");return 1;}
        }
        else if(strcmp(argv[i],"--scene")==0 && i+1<argc){
            if(setenv("IO_SCENE",argv[++i],1)!=0){perror("IO_SCENE");return 1;}
        }else if(strcmp(argv[i],"--capture-at")==0 && i+1<argc){
            char *end=NULL;
            const char *value=argv[++i];
            capture_at=strtod(value,&end);
            if(end==value || *end || !isfinite(capture_at) || capture_at<0. || capture_at>60.){
                fprintf(stderr,"Capture time must be between 0 and 60 seconds\n");return 1;
            }
            capture=true;
        }else if(strcmp(argv[i],"--benchmark-out")==0 && i+1<argc){
            benchmark.output=argv[++i];
        }else if(strcmp(argv[i],"--benchmark-frames")==0 && i+1<argc){
            if(!parse_count(argv[++i],&benchmark.frames)||!benchmark.frames)return 1;
        }else if(strcmp(argv[i],"--warmup")==0 && i+1<argc){
            if(!parse_count(argv[++i],&benchmark.warmup))return 1;
        }else if(strcmp(argv[i],"--benchmark-orbit")==0){
            benchmark.orbit=true;
        }else if(strcmp(argv[i],"--benchmark-realtime")==0){
            benchmark.realtime=true;
        }else if(strcmp(argv[i],"--benchmark-vsync")==0){
            benchmark.vsync=true;
        }else if(strcmp(argv[i],"--view-orbit")==0 && i+2<argc){
            char *end=NULL;const char *value=argv[++i];benchmark.view_yaw_degrees=strtof(value,&end);
            if(end==value||*end||!isfinite(benchmark.view_yaw_degrees)){fprintf(stderr,"Invalid view yaw\n");return 1;}
            value=argv[++i];benchmark.view_pitch_degrees=strtof(value,&end);
            if(end==value||*end||!isfinite(benchmark.view_pitch_degrees)){fprintf(stderr,"Invalid view pitch\n");return 1;}
        }else if(strcmp(argv[i],"--view-target")==0 && i+3<argc){
            float *components[]={&view_target.x,&view_target.y,&view_target.z};
            for(int axis=0;axis<3;axis++){char *end=NULL;const char *value=argv[++i];*components[axis]=strtof(value,&end);
                if(end==value||*end||!isfinite(*components[axis])){fprintf(stderr,"Invalid view target\n");return 1;}}
            view_target_set=true;
            benchmark.view_target_set=true;benchmark.view_target=view_target;
        }else if(strcmp(argv[i],"--benchmark-scene-distance")==0){
            benchmark.scene_distance=true;
        }else if(strcmp(argv[i],"--benchmark-watch")==0){
            benchmark.watch=true;
        }else if(strcmp(argv[i],"--benchmark-walkthrough")==0 && i+1<argc){
            char *end=NULL; const char *value=argv[++i]; unsigned long long id=strtoull(value,&end,10);
            if(value[0]=='-' || end==value || *end || !id){fprintf(stderr,"Invalid walkthrough actor ID\n");return 1;}
            benchmark.walkthrough=true;benchmark.walkthrough_actor=(uint64_t)id;
        }else{fprintf(stderr,"Usage: %s [--scene scene.json | --swing-inspector] [--editor] [--joint-guides item] [--physical-reactions item] [--tick-hz 4..1000] [--vsync] [--eco] [--max-fps 10..1000] [--single-thread] [--no-hud] [--smoke-test | --capture-at seconds | --benchmark-out result.json [--benchmark-frames N] [--warmup N] [--benchmark-orbit] [--benchmark-scene-distance]]\n",argv[0]);return 1;}
    }
    if(smoke && capture){fprintf(stderr,"Choose either smoke testing or capture\n");return 1;}
    if(editor && (smoke||benchmark.output||!getenv("IO_SCENE"))){fprintf(stderr,"Editor requires --scene and cannot benchmark/smoke test\n");return 1;}
    if(workbench && (editor||smoke||capture||benchmark.output||!getenv("IO_SCENE"))){fprintf(stderr,"Workbench requires --scene and cannot combine with other editor or capture modes\n");return 1;}
    if(benchmark.output && (smoke||capture)){fprintf(stderr,"Benchmark cannot run with smoke/capture\n");return 1;}
    if(benchmark.output && vsync){fprintf(stderr,"Use --benchmark-vsync for benchmarks\n");return 1;}
    if(benchmark.realtime && (!benchmark.output||single_thread||animation_preview||editor||workbench)){
        fprintf(stderr,"Realtime benchmark requires --benchmark-out and the worker simulation\n");return 1;
    }
    if(benchmark.walkthrough && (!benchmark.output || !benchmark.realtime || !benchmark.vsync || benchmark.frames<4 || view_target_set || benchmark.orbit)) {
        fprintf(stderr,"Walkthrough needs a realtime VSync benchmark with at least four frames, without view-target or benchmark-orbit\n");return 1;
    }
    const bool gameplay = !editor && !workbench && !animation_preview && !smoke && !capture && !benchmark.output;
    if(!gameplay && (eco || max_fps)){
        fprintf(stderr,"--eco and --max-fps are gameplay options only\n");return 1;
    }
    if(gameplay && !max_fps)max_fps=144;
    int smoke_frame = 0;
    float *first_pose=NULL;size_t first_joint_count=0;
    SDL_SetHint(SDL_HINT_TRACKPAD_IS_TOUCH_ONLY,"1");
    SDL_SetHint(SDL_HINT_TOUCH_MOUSE_EVENTS,"0");
    if (SDL_Init(SDL_INIT_VIDEO) != 0) {
        fprintf(stderr, "SDL_Init failed: %s\n", SDL_GetError());
        return 1;
    }

    SDL_GL_SetAttribute(SDL_GL_CONTEXT_MAJOR_VERSION, 4);
    SDL_GL_SetAttribute(SDL_GL_CONTEXT_MINOR_VERSION, 1);
    SDL_GL_SetAttribute(SDL_GL_CONTEXT_PROFILE_MASK, SDL_GL_CONTEXT_PROFILE_CORE);
    SDL_GL_SetAttribute(SDL_GL_DEPTH_SIZE, 24);
    SDL_GL_SetAttribute(SDL_GL_STENCIL_SIZE, 8);
    SDL_GL_SetAttribute(SDL_GL_DOUBLEBUFFER, 1);

    SDL_Window *window = NULL;
    SDL_GLContext context = NULL;
    if (!create_window(&window, &context, display, fullscreen, eco)) {
        SDL_Quit();
        return 1;
    }

    if (SDL_GL_MakeCurrent(window, context) != 0) {
        fprintf(stderr, "SDL_GL_MakeCurrent failed: %s\n", SDL_GetError());
        SDL_GL_DeleteContext(context);
        SDL_DestroyWindow(window);
        SDL_Quit();
        return 1;
    }

    if (gameplay) input_prepare_gameplay();

    // Rendering and simulation have independent clocks. Tools and benchmarks
    // retain their own presentation policy.
    FrameClock frame_clock = {0};
    Presentation pacing = {0};
    if (!benchmark.output) {
        set_pacing(&pacing, vsync || !gameplay);
    }

    Renderer renderer = {0};
    if (!renderer_init(&renderer)) {
        SDL_GL_DeleteContext(context);
        SDL_DestroyWindow(window);
        SDL_Quit();
        return 1;
    }

    bool threaded = !animation_preview && !editor && !workbench && !single_thread && !smoke && !capture && (!benchmark.output||benchmark.realtime);
    IoApp *app = threaded ? io_app_new_realtime() : io_app_new();
    if (app == NULL) {
        renderer_destroy(&renderer);
        SDL_GL_DeleteContext(context);
        SDL_DestroyWindow(window);
        SDL_Quit();
        return 1;
    }

    EditorUi ui={0};
    WorkbenchUi workbench_ui={0};
    if(editor){
        SDL_SetWindowMinimumSize(window,1100,700);
        if(!editor_ui_init(&ui,app)){
            io_app_free(app);renderer_destroy(&renderer);SDL_GL_DeleteContext(context);
            SDL_DestroyWindow(window);SDL_Quit();return 1;
        }
    }
    if(workbench){
        SDL_SetWindowMinimumSize(window,1100,700);
        if(!workbench_ui_init(&workbench_ui,app,workbench_port)){
            io_app_free(app);renderer_destroy(&renderer);SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();return 1;
        }
    }
    fprintf(stderr,"Simulation target: %u Hz (%s)\n",io_app_tick_hz(app),threaded?"worker":"synchronous");
    if(view_target_set&&!io_app_set_camera_target(app,io_app_active_camera(app),view_target)){
        fprintf(stderr,"Cannot set initial view target\n");io_app_free(app);renderer_destroy(&renderer);SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();return 1;
    }
    if((benchmark.view_yaw_degrees!=0.f||benchmark.view_pitch_degrees!=0.f) &&
       !io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=benchmark.view_yaw_degrees*0.01745329252f,.y=benchmark.view_pitch_degrees*0.01745329252f})){
        fprintf(stderr,"Cannot set initial view orbit\n");io_app_free(app);renderer_destroy(&renderer);SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();return 1;
    }
    if(benchmark.output){
        benchmark.hud=show_hud;
        int result=benchmark_run(window,&renderer,app,&benchmark);
        io_app_free(app);renderer_destroy(&renderer);
        SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();
        return result;
    }
    if(capture){
        /* Deterministic simulation advance for visual regression snapshots. */
        double remaining=capture_at;
        while(remaining>0.){
            double step=remaining<0.125?remaining:0.125;
            io_app_update(app,(float)step);
            remaining-=step;
        }
    }
    AttentionUi attention={0};
    bool attention_enabled=!editor&&!workbench&&show_hud&&!smoke&&!capture;
    if(attention_enabled&&!attention_ui_init(&attention)){
        io_app_free(app);renderer_destroy(&renderer);
        SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();return 1;
    }
    bool running = true;
    InputTrackpad trackpad={0};
    uint64_t last_title = 0;
    uint64_t last_live_frame = 0;
    const char *live_frame_path=getenv("IO_LIVE_FRAME");
    uint64_t last_tick = SDL_GetPerformanceCounter();
    int exit_code = 0;
    while (running) {
        if (!wait_for_frame_slot(&pacing)) {
            fprintf(stderr,"GPU frame wait failed\n");
            exit_code=1;break;
        }
        unsigned limit = max_fps;
        if (pacing.fallback && (!limit || limit > 60)) limit = 60;
        if (eco && !(SDL_GetWindowFlags(window) & SDL_WINDOW_INPUT_FOCUS) && limit > 15)
            limit = 15;
        wait_for_frame_time(&frame_clock, limit);
        if(workbench && io_app_workbench_poll(app)){running=false;break;}
        int input_width,input_height;SDL_GetWindowSize(window,&input_width,&input_height);
        io_app_set_viewport(app,io_app_active_camera(app),input_width,input_height);
        IoControlState controls=io_app_control_state(app);
        if(editor)editor_ui_refresh(&ui,app,input_width,input_height);
        if(workbench)workbench_ui_refresh(&workbench_ui,app,input_width,input_height);
        if(attention_enabled)attention_ui_refresh(&attention,app,input_width,input_height);
        SDL_Event event;
        uint64_t event_start = SDL_GetPerformanceCounter();
        while (SDL_PollEvent(&event)) {
            if(gameplay && event.type==SDL_KEYDOWN && event.key.keysym.sym==SDLK_v &&
               !(event.key.keysym.mod & (KMOD_GUI|KMOD_CTRL|KMOD_ALT))){
                if(!event.key.repeat){
                    set_pacing(&pacing, !(pacing.synced || pacing.fallback));
                    hud_reset(&renderer.hud);
                    last_title=0;
                }
                continue;
            }
            if(animation_preview){
                if(event.type==SDL_WINDOWEVENT && event.window.event==SDL_WINDOWEVENT_FOCUS_LOST) speed_drag=false;
                if(event.type==SDL_MOUSEBUTTONDOWN && event.button.button==SDL_BUTTON_LEFT &&
                   event.button.x>=20 && event.button.x<=360 && event.button.y>=input_height-92 && event.button.y<=input_height-16){
                    speed_drag=true; SDL_CaptureMouse(SDL_TRUE);
                }
                if(speed_drag && (event.type==SDL_MOUSEMOTION || (event.type==SDL_MOUSEBUTTONDOWN && event.button.button==SDL_BUTTON_LEFT) || (event.type==SDL_MOUSEBUTTONUP && event.button.button==SDL_BUTTON_LEFT))){
                    int x=event.type==SDL_MOUSEMOTION?event.motion.x:event.button.x;
                    preview_speed=roundf(fminf(1.f,fmaxf(0.f,(x-36.f)/300.f))*200.f)/100.f;
                    if(event.type==SDL_MOUSEBUTTONUP){speed_drag=false;SDL_CaptureMouse(SDL_FALSE);}
                    continue;
                }
            }
            if(attention_enabled&&attention_ui_event(&attention,&event))continue;
            if(input_trackpad_event(&trackpad,&event))continue;
            if(workbench && workbench_ui_event(&workbench_ui,app,&event))continue;
            if(editor && editor_ui_event(&ui,app,&event))continue;
            /* Absolute combat aim is sampled once per frame, never also orbit-dragged. */
            if(controls.pointer_aim && event.type==SDL_MOUSEMOTION)continue;
            IoGameAction game_action;
            InputResult game_result=input_game_translate(&event,controls.enabled!=0&&!workbench&&(!editor||ui.view.playing),&game_action);
            if(game_result==INPUT_CONSUMED)continue;
            if(game_result==INPUT_ACTION){
                if(game_action.kind==7 && !editor && show_hud && hud_contains_point(&renderer.hud,game_action.x,game_action.y))continue;
                if(!io_app_game_action(app,game_action.kind,game_action.slot,game_action.x,game_action.y))
                    fprintf(stderr,"Game action rejected or queue full\n");
                continue;
            }
            IoAction action;
            InputResult result = input_translate(&event, &action);
            if (result == INPUT_QUIT) {
                if(editor&&!editor_ui_quit(&ui,app,window))continue;
                if(workbench&&!workbench_ui_quit(&workbench_ui,app,window))continue;
                running = false;
                break;
            }
            if (result == INPUT_ACTION && !io_app_dispatch(app, action)) {
                fprintf(stderr, "Application action rejected: %u\n", action.kind);
            }
        }

        double event_ms = 1000. * (SDL_GetPerformanceCounter() - event_start) / SDL_GetPerformanceFrequency();
        if (gameplay && event_ms > 100.)
            fprintf(stderr, "Slow input frame: SDL event loop took %.1f ms\n", event_ms);

        if(attention_enabled)attention_ui_submit(&attention,app);

        IoAction gestures[2];
        unsigned gesture_count=input_trackpad_actions(&trackpad,gestures);
        bool gesture_focus=(SDL_GetWindowFlags(window)&SDL_WINDOW_INPUT_FOCUS)!=0;
        if(!gesture_focus)input_trackpad_reset(&trackpad);
        for(unsigned i=0;gesture_focus && i<gesture_count;i++){
            if((editor && ui.editing)||(workbench && workbench_ui.editing))continue;
            io_app_dispatch(app,gestures[i]);
        }
        if (!running) {
            break;
        }
        uint64_t now = SDL_GetPerformanceCounter();
        float elapsed = (float)((double)(now-last_tick)/(double)SDL_GetPerformanceFrequency());
        last_tick=now;
        if(controls.enabled && !smoke && !capture && !workbench && (!editor||ui.view.playing)){
            const Uint8 *keys=SDL_GetKeyboardState(NULL);
            bool focused=(SDL_GetWindowFlags(window)&SDL_WINDOW_INPUT_FOCUS)!=0&&(!editor||(!ui.editing&&!ui.mouse_capture));
            IoGameAction orbit;
            if(input_game_camera(keys,focused,elapsed,&orbit)==INPUT_ACTION)
                io_app_game_action(app,orbit.kind,orbit.slot,orbit.x,orbit.y);
            /* Apply orbit before converting held WASD through the current camera basis. */
            controls=io_app_control_state(app);
            bool moving=controls.free_movement && focused;
            int mx,my; Uint32 buttons=SDL_GetMouseState(&mx,&my);
            bool pointer=focused && controls.pointer_aim && input_width>0 && input_height>0;
            io_app_game_action(app,15,pointer,pointer?2.f*(float)mx/(float)input_width-1.f:0.f,
                pointer?2.f*(float)my/(float)input_height-1.f:0.f);
            float x=moving?(float)(keys[SDL_SCANCODE_D]-keys[SDL_SCANCODE_A]):0.f;
            float y=moving?(float)(keys[SDL_SCANCODE_W]-keys[SDL_SCANCODE_S]):0.f;
            io_app_game_action(app,2,0,x,y);
            bool attack=pointer && (buttons&SDL_BUTTON_LMASK) && !hud_contains_point(&renderer.hud,(float)mx,(float)my);
            io_app_game_action(app,14,attack,0,0);
            bool rotate=pointer && (buttons&SDL_BUTTON_RMASK) && !hud_contains_point(&renderer.hud,(float)mx,(float)my);
            io_app_game_action(app,16,rotate,0,0);
            io_app_game_action(app,12,moving && (keys[SDL_SCANCODE_LSHIFT] || keys[SDL_SCANCODE_RSHIFT]),0,0);
        }
        if(!workbench)io_app_update(app,capture?0.f:(smoke?0.125f:elapsed*(animation_preview?preview_speed:1.f)));
        int width, height, drawable_width, drawable_height;
        // Query both sizes each frame to also catch moves between displays with different DPI.
        SDL_GetWindowSize(window, &width, &height);
        SDL_GL_GetDrawableSize(window, &drawable_width, &drawable_height);
        if ((SDL_GetWindowFlags(window) & SDL_WINDOW_MINIMIZED) ||
            !renderer_resize(&renderer, width, height, drawable_width, drawable_height)) {
            hud_reset(&renderer.hud);
            SDL_Delay(16);
            continue;
        }

        IoCameraId camera = io_app_active_camera(app);
        IoFrame frame = {0};
        if (!io_app_set_viewport(app, camera, width, height) ||
            !io_app_frame(app, camera, &frame)) {
            fprintf(stderr, "Cannot prepare camera %" PRIu64 "\n", camera);
            io_app_free(app);
            renderer_destroy(&renderer);
            SDL_GL_DeleteContext(context);
            SDL_DestroyWindow(window);
            SDL_Quit();
            return 1;
        }

        /* Frame preparation resolves camera collision; project HUD anchors only
           after that so overlays and geometry use the same final camera. */
        IoGameView game;
        io_app_game_view(app,&game);hud_set_game(&renderer.hud,&game);
        if(!renderer_draw(&renderer,&frame)){exit_code=1;break;}
        if(!editor && frame.guide_ends[2]>0 && !renderer_draw_guides(&renderer,&frame)){exit_code=1;break;}
        if(!editor && !workbench && show_hud && !smoke && !capture && !renderer_draw_hud(&renderer)){exit_code=1;break;}
        if(animation_preview && !smoke && !capture){
            HudElement e[5]={0};
            e[0]=(HudElement){.x=20,.y=height-92,.w=340,.h=76,.color={.025f,.045f,.05f,.95f}};
            e[1]=(HudElement){.x=32,.y=height-80,.scale=1.5f,.color={1,.85f,.15f,1}};
            snprintf(e[1].text,sizeof(e[1].text),"SWING SPEED %.2fX",preview_speed);
            e[2]=(HudElement){.x=36,.y=height-46,.w=300,.h=5,.color={.2f,.28f,.3f,1}};
            e[3]=(HudElement){.x=32+150*preview_speed,.y=height-52,.w=8,.h=17,.color={1,.85f,.15f,1}};
            e[4]=(HudElement){.x=32,.y=height-27,.scale=1.f,.color={.75f,.85f,.85f,1},.text="0X PAUSE                         2X"};
            if(!hud_draw_elements(&renderer.hud,width,height,e,5)){exit_code=1;break;}
        }
        if(attention_enabled){
            attention_ui_refresh(&attention,app,width,height);
            if(!attention_ui_draw(&attention)){exit_code=1;break;}
        }
        if(editor){
            editor_ui_refresh(&ui,app,width,height);
            if((!ui.view.playing&&!ui.view.preview&&!renderer_draw_guides(&renderer,&frame))||!editor_ui_draw(&ui)){exit_code=1;break;}
        }
        if(workbench){workbench_ui_refresh(&workbench_ui,app,width,height);if(!workbench_ui_draw(&workbench_ui)){exit_code=1;break;}}
        if(live_frame_path && SDL_GetTicks64()-last_live_frame>=500){
            capture_live_frame(drawable_width,drawable_height,live_frame_path);
            last_live_frame=SDL_GetTicks64();
        }
        if(capture){
            if(!capture_smoke_frame(drawable_width,drawable_height,"build/capture.ppm"))exit_code=1;
            fprintf(stderr,"Captured at %.3f seconds to build/capture.ppm\n",capture_at);
            running=false;
        }
        if(gameplay && !last_title){
            SDL_SetWindowTitle(window,"io");
            last_title=SDL_GetTicks64();
        }else if(!gameplay && (!last_title || SDL_GetTicks64()-last_title>1000 || smoke)){
            char title[256];
            snprintf(title,sizeof(title),"io | Camera %" PRIu64 " | %zu/%" PRIu64 " visible | %" PRIu64
                " candidates | %" PRIu64 " active | target %.0f,%.0f | distance %.0f",
                camera,frame.instance_count,frame.world_items,frame.candidates,frame.active_simulations,
                frame.target.x,frame.target.y,frame.render_distance);
            IoWorkerStats stats;
            if(io_app_worker_stats(app,&stats)){
                size_t used=strlen(title);
                snprintf(title+used,sizeof(title)-used," | sim #%" PRIu64 " %.1fms | age %.0fms | late %" PRIu64 " | %s",
                    stats.tick,stats.simulation_ms,stats.snapshot_age_ms,stats.overruns,
                    stats.status==1?"worker":"WORKER STOPPED");
            }
            SDL_SetWindowTitle(window,title);last_title=SDL_GetTicks64();
        }
        if(smoke){
            if(smoke_frame==0){
                if(frame.instance_count==0 || frame.joint_count==0){exit_code=1;break;}
                if(!capture_smoke_frame(drawable_width,drawable_height,"build/smoke.ppm")){exit_code=1;break;}
                first_joint_count=frame.joint_count;
                first_pose=malloc(first_joint_count*16*sizeof(float));
                if(!first_pose){exit_code=1;break;}
                memcpy(first_pose,frame.joint_matrices,first_joint_count*16*sizeof(float));
                fprintf(stderr,"Visible: %zu / %" PRIu64 "; candidates: %" PRIu64 "\n",
                    frame.instance_count,frame.world_items,frame.candidates);
            }
            if(smoke_frame==1){
                if(frame.joint_count!=first_joint_count || memcmp(first_pose,frame.joint_matrices,first_joint_count*16*sizeof(float))==0){
                    fprintf(stderr,"FAIL: skeletal pose did not advance\n");exit_code=1;break;
                }
                if(!capture_smoke_frame(drawable_width,drawable_height,"build/smoke-animated.ppm")){exit_code=1;break;}
                fprintf(stderr,"PASS: %zu joint matrices animate\n",frame.joint_count);
            }
            smoke_frame++;
            if(smoke_frame==2)io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ORBIT,.x=0.5f,.y=0.1f});
            if(smoke_frame==3)io_app_dispatch(app,(IoAction){.kind=IO_ACTION_ZOOM,.x=-5.f});
            if(smoke_frame==4)io_app_dispatch(app,(IoAction){.kind=IO_ACTION_NEW_CAMERA});
            if(smoke_frame==5)io_app_set_camera_target(app,io_app_active_camera(app),(IoVec3){100.f,100.f,0.f});
            if(smoke_frame==6)io_app_dispatch(app,(IoAction){.kind=IO_ACTION_NEXT_CAMERA});
            if(smoke_frame==7)SDL_SetWindowSize(window,900,650);
            if(smoke_frame==8)running=false;
        }
        if (gameplay) {
            pacing.oldest = pacing.previous;
            pacing.previous = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            if (!pacing.previous) { fprintf(stderr,"Cannot create GPU frame fence\n");exit_code=1;break; }
        }
        SDL_GL_SwapWindow(window);
        if(show_hud && !smoke && !capture){
            IoWorkerStats stats;
            bool has_worker=io_app_worker_stats(app,&stats);
            hud_presented(&renderer.hud,(double)SDL_GetPerformanceCounter()/(double)SDL_GetPerformanceFrequency(),
                has_worker?&stats:NULL);
        }
    }

    if (pacing.oldest) glDeleteSync(pacing.oldest);
    if (pacing.previous) glDeleteSync(pacing.previous);
    free(first_pose);
    if(editor)editor_ui_destroy(&ui);
    if(workbench)workbench_ui_destroy(&workbench_ui);
    if(attention_enabled)attention_ui_destroy(&attention);
    io_app_free(app);
    renderer_destroy(&renderer);
    SDL_GL_DeleteContext(context);
    SDL_DestroyWindow(window);
    SDL_Quit();
    if(smoke && exit_code==0)fprintf(stderr,"PASS: native GPU rendering, camera controls, and resize\n");
    return exit_code;
}
