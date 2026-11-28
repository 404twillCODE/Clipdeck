from pathlib import Path
import json,logging,os,queue,re,sys,threading,time
from logging.handlers import RotatingFileHandler
from sorter import make_engine, VIDEO_TYPES

sys.stdout.reconfigure(encoding='utf-8');sys.stdin.reconfigure(encoding='utf-8-sig')
TEST='--test' in sys.argv

DATA=Path(os.environ['APPDATA'])/'OBS File Sorter'
DATA.mkdir(parents=True,exist_ok=True)
CONFIG=DATA/'settings.json'
out_lock=threading.Lock();stopped=threading.Event();jobs=queue.Queue();threads={}
protocol=sys.stdout
def emit(event):
    with out_lock:
        protocol.write(json.dumps(event,ensure_ascii=False)+'\n');protocol.flush()

class Activity(logging.Handler):
    def emit(self,record):
        if record.levelno>=logging.INFO:
            emit({'type':'activity','level':record.levelname.lower(),'message':record.getMessage(),'time':time.time()})

logger=logging.getLogger('obs-sorter');logger.setLevel(logging.DEBUG)
log=RotatingFileHandler(DATA/'obs_sorter.log',maxBytes=5_000_000,backupCount=3,encoding='utf-8')
log.setFormatter(logging.Formatter('%(asctime)s - %(levelname)s - %(message)s'))
logger.addHandler(log);logger.addHandler(Activity())
config=json.loads(CONFIG.read_text(encoding='utf-8-sig'))
engine=make_engine(config,CONFIG,emit,stopped,jobs.put)

def work():
    while True:
        action=jobs.get()
        try:
            if action is None:return
            emit({'type':'busy','value':True})
            action()
        except Exception:
            logger.exception('Could not finish the requested action')
            emit({'type':'notice','level':'error','message':'The action could not finish. See the activity log for details.'})
        finally:
            emit({'type':'busy','value':False});jobs.task_done()

worker=threading.Thread(target=work,daemon=True);worker.start()
original_sort=engine.run_sorter
def sort():
    if not stopped.is_set():original_sort()
engine.run_sorter=sort

def launch_feature(name,target):
    if name in threads and threads[name].is_alive():return
    thread=threading.Thread(target=target,daemon=True,name=name);threads[name]=thread;thread.start()

def start_features():
    launch_feature('maintenance',maintenance)

def maintenance():
    while not stopped.wait(30):
        jobs.put(maintain)

def maintain():
    if stopped.is_set():return
    if not config.get('source_folder'):return
    try:
        engine.sync_vault()
        engine.cleanup_old_folders()
    except (ValueError,OSError):pass

def hotkeys():
    try:
        import keyboard
        engine.listen_for_hotkeys()
    except Exception:
        logger.exception('Global hotkeys are unavailable')
        emit({'type':'notice','level':'warning','message':'Hotkeys could not start. The Sort clips button is still available.'})

def snapshot():
    while not stopped.is_set():
        source=config.get('source_folder','')
        exists=Path(source).is_dir() if source else False
        extensions={'.'+e.strip().lower().lstrip('.') for e in config.get('extensions','mp4').split(',')}
        try:pending=sum(p.is_file() and p.suffix.lower() in extensions for p in Path(source).iterdir()) if exists else 0
        except OSError:pending=0
        emit({'type':'snapshot','pending':pending,'source_available':exists,'vault':bool(config.get('vault_destination_folder'))})
        stopped.wait(3)

if not TEST:
    start_features();launch_feature('hotkeys',hotkeys);launch_feature('snapshot',snapshot)
emit({'type':'ready','config':config})
try:
    for line in sys.stdin:
        try:command=json.loads(line)
        except ValueError:continue
        action=command.get('action')
        if action=='shutdown':break
        if action in ('save','sort','preview'):
            # Serialize settings and operations so background work cannot see half an edit.
            def request(command=command,action=action):
                settings=command.get('settings')
                if action=='preview':
                    candidate=dict(config);candidate.update(settings or {})
                    try:make_engine(candidate,CONFIG,emit,stopped).preview()
                    except (ValueError,OSError) as error:emit({'type':'notice','level':'error','message':str(error)})
                    return
                if settings:
                    config.update(settings);engine.save_configurations()
                    emit({'type':'saved'})
                if action=='sort':
                    try:engine.run_sorter()
                    except (ValueError,OSError) as error:emit({'type':'notice','level':'error','message':str(error)})
            jobs.put(request)
except Exception:logger.exception('Backend input failed')
finally:
    stopped.set()
    try:
        import keyboard
        keyboard.unhook_all_hotkeys()
    except Exception:pass
    # Let any current sort finish safely before the worker exits.
    jobs.put(None);worker.join()
    for name,thread in threads.items():
        if name not in ('hotkeys','snapshot'):thread.join()
    logger.info('OBS File Sorter closed')
