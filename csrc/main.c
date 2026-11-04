#include <SDL2/SDL.h>
#include <OpenGL/gl3.h>
#include <string.h>
#include <inttypes.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

#include "io.h"
#include "renderer.h"
#include "input.h"
#include "benchmark.h"
#include "editor_ui.h"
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

static bool create_window(SDL_Window **window, SDL_GLContext *context) {
    const int sample_counts[] = {4, 2, 0};
    for (size_t i = 0; i < sizeof(sample_counts) / sizeof(sample_counts[0]); i += 1) {
        int samples = sample_counts[i];
        if (SDL_GL_SetAttribute(SDL_GL_MULTISAMPLEBUFFERS, samples > 0 ? 1 : 0) != 0 ||
            SDL_GL_SetAttribute(SDL_GL_MULTISAMPLESAMPLES, samples) != 0) {
            fprintf(stderr, "Cannot request %dx MSAA: %s\n", samples, SDL_GetError());
            continue;
        }
        *window = SDL_CreateWindow(
            "io", SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED, 1280, 800,
            SDL_WINDOW_OPENGL | SDL_WINDOW_RESIZABLE | SDL_WINDOW_ALLOW_HIGHDPI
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

int main(int argc, char **argv) {
    bool smoke=false;
    bool capture=false;
    bool single_thread=false;
    bool show_hud=true;
    bool editor=false;
    bool animation_preview=false, speed_drag=false;
    float preview_speed=0.25f;
    double capture_at=0.;
    BenchmarkOptions benchmark={.frames=600,.warmup=120};
    for(int i=1;i<argc;i++){
        if(strcmp(argv[i],"--smoke-test")==0)smoke=true;
        else if(strcmp(argv[i],"--single-thread")==0)single_thread=true;
        else if(strcmp(argv[i],"--editor")==0)editor=true;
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
        }else if(strcmp(argv[i],"--benchmark-watch")==0){
            benchmark.watch=true;
        }else{fprintf(stderr,"Usage: %s [--scene scene.json | --swing-inspector] [--editor] [--joint-guides item] [--physical-reactions item] [--tick-hz 4..1000] [--single-thread] [--no-hud] [--smoke-test | --capture-at seconds | --benchmark-out result.json [--benchmark-frames N] [--warmup N] [--benchmark-orbit]]\n",argv[0]);return 1;}
    }
    if(smoke && capture){fprintf(stderr,"Choose either smoke testing or capture\n");return 1;}
    if(editor && (smoke||benchmark.output||!getenv("IO_SCENE"))){fprintf(stderr,"Editor requires --scene and cannot benchmark/smoke test\n");return 1;}
    if(benchmark.output && (smoke||capture)){fprintf(stderr,"Benchmark cannot run with smoke/capture\n");return 1;}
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
    if (!create_window(&window, &context)) {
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

    bool vsync = SDL_GL_SetSwapInterval(1) == 0;

    Renderer renderer = {0};
    if (!renderer_init(&renderer)) {
        SDL_GL_DeleteContext(context);
        SDL_DestroyWindow(window);
        SDL_Quit();
        return 1;
    }

    bool threaded = !animation_preview && !editor && !single_thread && !smoke && !capture && !benchmark.output;
    IoApp *app = threaded ? io_app_new_realtime() : io_app_new();
    if (app == NULL) {
        renderer_destroy(&renderer);
        SDL_GL_DeleteContext(context);
        SDL_DestroyWindow(window);
        SDL_Quit();
        return 1;
    }

    EditorUi ui={0};
    if(editor){
        SDL_SetWindowMinimumSize(window,1100,700);
        if(!editor_ui_init(&ui,app)){
            io_app_free(app);renderer_destroy(&renderer);SDL_GL_DeleteContext(context);
            SDL_DestroyWindow(window);SDL_Quit();return 1;
        }
    }
    fprintf(stderr,"Simulation target: %u Hz (%s)\n",io_app_tick_hz(app),threaded?"worker":"synchronous");
    hud_set_tick_hz(&renderer.hud,io_app_tick_hz(app));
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
    bool attention_enabled=!editor&&show_hud&&!smoke&&!capture;
    if(attention_enabled&&!attention_ui_init(&attention)){
        io_app_free(app);renderer_destroy(&renderer);
        SDL_GL_DeleteContext(context);SDL_DestroyWindow(window);SDL_Quit();return 1;
    }
    bool running = true;
    InputTrackpad trackpad={0};
    uint64_t last_title = 0;
    uint64_t last_tick = SDL_GetPerformanceCounter();
    int exit_code = 0;
    while (running) {
        int input_width,input_height;SDL_GetWindowSize(window,&input_width,&input_height);
        io_app_set_viewport(app,io_app_active_camera(app),input_width,input_height);
        IoGameView game={0};io_app_game_view(app,&game);
        if(editor)editor_ui_refresh(&ui,app,input_width,input_height);
        if(attention_enabled)attention_ui_refresh(&attention,app,input_width,input_height);
        SDL_Event event;
        while (SDL_PollEvent(&event)) {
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
            if(editor && editor_ui_event(&ui,app,&event))continue;
            /* Absolute combat aim is sampled once per frame, never also orbit-dragged. */
            if(game.pointer_aim && event.type==SDL_MOUSEMOTION)continue;
            IoGameAction game_action;
            InputResult game_result=input_game_translate(&event,game.enabled!=0&&(!editor||ui.view.playing),&game_action);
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
                running = false;
                break;
            }
            if (result == INPUT_ACTION && !io_app_dispatch(app, action)) {
                fprintf(stderr, "Application action rejected: %u\n", action.kind);
            }
        }

        if(attention_enabled)attention_ui_submit(&attention,app);

        IoAction gestures[2];
        unsigned gesture_count=input_trackpad_actions(&trackpad,gestures);
        bool gesture_focus=(SDL_GetWindowFlags(window)&SDL_WINDOW_INPUT_FOCUS)!=0;
        if(!gesture_focus)input_trackpad_reset(&trackpad);
        for(unsigned i=0;gesture_focus && i<gesture_count;i++){
            if(editor && ui.editing)continue;
            io_app_dispatch(app,gestures[i]);
        }
        if (!running) {
            break;
        }
        uint64_t now = SDL_GetPerformanceCounter();
        float elapsed = (float)((double)(now-last_tick)/(double)SDL_GetPerformanceFrequency());
        last_tick=now;
        if(game.enabled && !smoke && !capture && (!editor||ui.view.playing)){
            const Uint8 *keys=SDL_GetKeyboardState(NULL);
            bool focused=(SDL_GetWindowFlags(window)&SDL_WINDOW_INPUT_FOCUS)!=0&&(!editor||(!ui.editing&&!ui.mouse_capture));
            IoGameAction orbit;
            if(input_game_camera(keys,focused,elapsed,&orbit)==INPUT_ACTION)
                io_app_game_action(app,orbit.kind,orbit.slot,orbit.x,orbit.y);
            /* Apply orbit before converting held WASD through the current camera basis. */
            io_app_game_view(app,&game);
            bool moving=game.free_movement && focused;
            int mx,my; Uint32 buttons=SDL_GetMouseState(&mx,&my);
            bool pointer=focused && game.pointer_aim && input_width>0 && input_height>0;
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
        io_app_update(app,capture?0.f:(smoke?0.125f:elapsed*(animation_preview?preview_speed:1.f)));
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
        io_app_game_view(app,&game);hud_set_game(&renderer.hud,&game);
        if(!renderer_draw(&renderer,&frame)){exit_code=1;break;}
        if(!editor && frame.guide_ends[2]>0 && !renderer_draw_guides(&renderer,&frame)){exit_code=1;break;}
        if(!editor && show_hud && !smoke && !capture && !renderer_draw_hud(&renderer)){exit_code=1;break;}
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
        if(capture){
            if(!capture_smoke_frame(drawable_width,drawable_height,"build/capture.ppm"))exit_code=1;
            fprintf(stderr,"Captured at %.3f seconds to build/capture.ppm\n",capture_at);
            running=false;
        }
        if(SDL_GetTicks64()-last_title>250 || smoke){
            char title[256];
            snprintf(title,sizeof(title),"io | Camera %" PRIu64 " | %zu/%" PRIu64 " visible | %" PRIu64
                " candidates | %" PRIu64 " active | target %.0f,%.0f | distance %.0f",
                camera,frame.instance_count,frame.world_items,frame.candidates,frame.active_simulations,
                frame.target.x,frame.target.y,frame.render_distance);
            SDL_SetWindowTitle(window,title);last_title=SDL_GetTicks64();
            IoWorkerStats stats;
            if(io_app_worker_stats(app,&stats)){
                size_t used=strlen(title);
                snprintf(title+used,sizeof(title)-used," | sim #%" PRIu64 " %.1fms | age %.0fms | late %" PRIu64 " | %s",
                    stats.tick,stats.simulation_ms,stats.snapshot_age_ms,stats.overruns,
                    stats.status==1?"worker":"WORKER STOPPED");
                SDL_SetWindowTitle(window,title);
            }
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
        SDL_GL_SwapWindow(window);
        if (!vsync) {
            SDL_Delay(16);
        }
        if(show_hud && !smoke && !capture){
            IoWorkerStats stats;
            bool has_worker=io_app_worker_stats(app,&stats);
            hud_presented(&renderer.hud,(double)SDL_GetPerformanceCounter()/(double)SDL_GetPerformanceFrequency(),
                has_worker?&stats:NULL);
        }
    }

    free(first_pose);
    if(editor)editor_ui_destroy(&ui);
    if(attention_enabled)attention_ui_destroy(&attention);
    io_app_free(app);
    renderer_destroy(&renderer);
    SDL_GL_DeleteContext(context);
    SDL_DestroyWindow(window);
    SDL_Quit();
    if(smoke && exit_code==0)fprintf(stderr,"PASS: native GPU rendering, camera controls, and resize\n");
    return exit_code;
}
