////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Command-processor interfaces.
//!
//! The GameLogic-crate CommandProcessor (handler_*.rs) was never driven:
//! Main's command executor owns C++ `GameLogic::logicMessageDispatcher`
//! for every receiving world. Only the shared manager interfaces remain.



